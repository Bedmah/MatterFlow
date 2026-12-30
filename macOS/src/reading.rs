//! Channel reads are snapshots of server activity. Thread read state and outbound
//! receipt plugins are deliberately independent of the sidebar's counters.
use super::*;
#[derive(Default, Debug, Clone, PartialEq)]
pub(super) struct Snapshot {
    pub channel: String,
    pub epoch: u64,
    pub at: i64,
    pub total: i64,
    pub roots: i64,
    mentions: i64,
    root_mentions: i64,
}
impl Chat {
    pub fn mentions(&self, ch: &Channel) -> i64 {
        self.members.get(&ch.id).map_or(0, |m| {
            if self.collapsed(ch) {
                m.mention_count_root.unwrap_or(m.mention_count)
            } else {
                m.mention_count
            }
        })
    }
    pub(super) fn activity(&self, key: &str) -> Option<Snapshot> {
        let c = self.channels.iter().find(|c| c.id == key)?;
        let m = self.members.get(key)?;
        Some(Snapshot {
            channel: key.to_string(),
            epoch: self.epoch,
            at: c.last_post_at,
            total: c.total_msg_count,
            roots: c.total_msg_count_root,
            mentions: m.mention_count,
            root_mentions: m.mention_count_root.unwrap_or_default(),
        })
    }
}
/// A channel summary can advance before the outstanding page, or a read
/// replica can lag behind it. A later socket post is not evidence that the
/// intervening range was loaded. Only a server page (or a known deletion
/// at the missing edge) can certify it. Retry with backoff while visible.
#[derive(Default)]
pub(super) struct TailCheck {
    missing: i64,
    due: Option<Instant>,
    probes: u8,
    pub(super) retry_error: Option<Error>,
}

impl TailCheck {
    pub(super) fn blocked(&self) -> bool { self.missing > 0 }

    pub(super) fn allows_cursor(&self, at: i64) -> bool {
        !self.blocked() || at < self.missing
    }

    fn observe(&mut self, expected: i64, loaded: i64, page: i64, deleted: impl Fn(i64) -> bool) {
        if self.blocked() && (page >= self.missing || deleted(self.missing)) {
            *self = Self::default();
        }
        if self.blocked() && expected > self.missing && expected > loaded && !deleted(expected) {
            self.missing = expected;
        } else if !self.blocked() && expected > loaded && !deleted(expected) {
            self.missing = expected;
            self.due = Some(Instant::now() + Duration::from_millis(350));
        }
    }

    fn observe_page(&mut self, feed: &mut Timeline, inline: bool, expected: i64, page: i64) {
        // A live arrival can be newer than a hole in the previous page. Restore
        // the missing boundary before looking at the last cached post.
        if !self.blocked() && feed.missing_tail > 0 {
            self.missing = feed.missing_tail;
            self.due = Some(Instant::now() + Duration::from_millis(350));
        }
        let loaded = feed.posts.last().map_or(0, |p| p.create_at);
        self.observe(expected, loaded, page, |at| feed.markers(None, inline).any(|t| t == at));
        feed.missing_tail = self.missing;
    }

    pub(super) fn failed(&mut self, e: Error) {
        if !self.blocked() { return; }
        self.retry_error = (e.uncertain() || matches!(e, Error::Rate(_))).then_some(e);
        if let Error::Rate(seconds) = e {
            self.due = Some(Instant::now() + Duration::from_secs(seconds.clamp(1, 86400)));
        }
    }

    fn probe(&mut self, now: Instant, ctx: &egui::Context) -> bool {
        let Some(at) = self.due else { return false };
        if let Some(wait) = at.checked_duration_since(now) {
            ctx.request_repaint_after(wait);
            return false;
        }
        let seconds = match self.probes { 0 => 2, 1 => 5, 2 => 15, _ => 60 };
        self.probes = self.probes.saturating_add(1);
        self.due = Some(now + Duration::from_secs(seconds));
        true
    }
}

// Older servers may omit last_root_post_at. last_post_at is still a safe
// root boundary when the server counts only roots in this channel.
fn tail_edge(ch: &Channel, inline: bool) -> i64 {
    if inline || (ch.last_root_post_at == 0
        && ch.total_msg_count_root > 0 && ch.total_msg_count_root == ch.total_msg_count)
    {
        ch.last_post_at
    } else {
        ch.last_root_post_at
    }
}

impl Chat {
    pub(super) fn check_main_tail(&mut self, page: i64) {
        if self.extra.context { return; }
        let Some(ch) = self.active() else { return };
        let inline = self.inline_channel(ch);
        let edge = tail_edge(ch, inline);
        self.reading.check.observe_page(&mut self.feed, inline, edge, page);
    }

    pub(super) fn check_side_tail(&mut self, page: i64) {
        let id = &self.split.id;
        if id.is_empty() || id == &self.current { return; }
        let Some(ch) = self.channels.iter().find(|c| &c.id == id) else { return };
        let inline = self.inline_channel(ch);
        let edge = tail_edge(ch, inline);
        let Some(feed) = self.extra.cache.get_mut(id) else { return };
        if feed.newer.is_some() { return; }
        self.split.check.observe_page(feed, inline, edge, page);
    }

    pub(super) fn check_thread_tail(&mut self, page: i64) {
        let Panel::Thread(id) = &self.panel else { return };
        let edge = self.extra.topic(id).map_or(0, |t| t.last_reply_at);
        let loaded = self.results.last().filter(|p| p.root_id == *id).map_or(0, |p| p.create_at);
        let feed = &self.feed;
        self.thread_ui.check.observe(edge, loaded, page, |at| feed.markers(Some(id), false).any(|t| t == at));
    }
}

impl Controller {
    pub(super) fn probe_missing_tails(&mut self, now: Instant) {
        if !self.chat.online || self.paused || self.api.is_none() { return; }
        if !self.chat.loading && !self.chat.extra.context
            && ((self.chat.reading.loaded && !self.chat.history_failed)
                || self.chat.reading.check.retry_error.is_some())
            && self.chat.reading.check.probe(now, &self.ctx)
        {
            self.page(false);
        }
        if ((self.chat.split.loaded && self.chat.split.error.is_none())
            || self.chat.split.check.retry_error.is_some())
            && !self.running("split-page") && self.chat.split.check.probe(now, &self.ctx)
        {
            self.side_page(false);
        }
        if self.chat.thread_ui.received_page && !self.chat.thread_ui.after
            && !self.chat.thread_ui.failed && !self.running("panel")
            && self.chat.thread_ui.check.probe(now, &self.ctx)
        {
            // Recover from the current cursor. Fetching the newest page
            // outright could jump past a long gap while the user scrolls.
            self.chat.thread_ui.after = true;
            self.next_replies();
        }
    }
}

#[derive(Default)]
pub(super) struct Reading {
    pub check: TailCheck,
    pub opened: Option<Snapshot>,
    pub loaded: bool,
    pub fetching: Option<Snapshot>,
    pub fetched: Option<Snapshot>,
    pub last: Option<Snapshot>,
    pub acknowledged: Option<Instant>,
    attempts: u8,
    retry: Option<Instant>,
}
pub(super) struct ManualRead {
    team: String,
    stamp: Snapshot,
    threads: Vec<(String, i64)>,
}
impl Controller {
    /// Explicit sidebar command. Do not select the room or replace an automatic /view.
    pub fn set_read(&mut self,id:&str,read:bool){
        if read {self.read_chat(id);return}
        let Some(api)=self.api.clone()else{return};
        if self.running("sidebar-unread")|| self.running("sidebar-read") || self.paused{return}
        let Some(ch)=self.chat.channels.iter().find(|ch|ch.id==id)else{return};
        let flat=self.chat.inline_channel(ch);
        let crt=self.chat.extra.crt;
        let team=self.chat.team.clone();
        let user=self.chat.me.id.clone();
        let id=id.to_owned();
        self.run("sidebar-unread",async move{
            let m=api.unread_tail(&id,&user,flat,crt).await?;
            Ok(Reply::UnreadTail(team,m))
        })
    }
    pub(super) fn finish_unread(&mut self,team:String,m:Membership){
        if self.chat.team!=team{return}
        let Some(old)=self.chat.members.get_mut(&m.channel_id)else{return};
        old.msg_count=m.msg_count;
        old.msg_count_root=m.msg_count_root;
        old.mention_count=m.mention_count;
        old.mention_count_root=m.mention_count_root;
        old.last_viewed_at=m.last_viewed_at;
        self.chat.desk.anchors.remove(&m.channel_id);
        if self.chat.pinned(&m.channel_id)
            && let Some(ch) = self.chat.channels.iter().find(|c| c.id == m.channel_id)
        {
            self.chat.manual_side_unread = Some((self.chat.split.token, ch.last_post_at));
        }
        if self.chat.current==m.channel_id{
            self.cancel("view");
            self.chat.reading.last=None;
            self.chat.keep_unread=true;
            self.chat.extra.unread=m.last_viewed_at;
            self.chat.feed.version+=1;
        }
        self.list_at=Some(Instant::now()+Duration::from_millis(650));
    }
    pub fn read_chat(&mut self, id: &str) {self.queue_read(id,true)}
    pub fn read_side(&mut self,id:&str){
        if !self.chat.pinned(id) || !self.foreground || self.paused || !self.chat.online ||
            self.running("sidebar-read") || self.running("sidebar-unread") {return}
        let Some(ch)=self.chat.channels.iter().find(|c|c.id==id) else{return};
        let stamp=ch.last_post_at;
        if self.chat.manual_side_unread.is_some_and(|(token, at)| {
            token == self.chat.split.token && stamp <= at
        }) {
            return;
        }
        let inline = self.chat.inline_channel(ch);
        let edge = tail_edge(ch, inline);
        // The bottom of an older window is not the bottom of the chat.
        let Some(t) = self.chat.extra.cache.get(id) else { return };
        if !self.chat.split.loaded || self.chat.split.error.is_some() || t.newer.is_some()
            || self.chat.split.check.blocked() {
            return;
        }
        if edge > 0 && t.posts.last().is_none_or(|p| p.create_at < edge)
            && !t.markers(None, inline).any(|at| at >= edge)
        {
            return;
        }
        if self.chat.split.read_attempt.is_some_and(|(at,time)|time.elapsed()<Duration::from_millis(if at==stamp{15000}else{600})){return}
        self.chat.split.read_attempt=Some((stamp,Instant::now()));
        self.queue_read(id,false)
    }
    fn queue_read(&mut self,id:&str,include_threads:bool){
        let c = &mut self.chat;
        if self.paused
            || self.api.is_none()
            || c.pending_reads.iter().any(|r| r.stamp.channel == id)
        {
            return;
        }
        let Some(stamp) = c.activity(id) else { return };
        let mut threads = Vec::new();
        if include_threads && c.extra.crt {
            for t in c.extra.unread_topics().filter(|t| {
                t.post.as_ref().is_some_and(|p| p.channel_id == id) && t.last_reply_at > 0
            }) {
                threads.push((t.id.clone(), t.last_reply_at));
            }
            threads.sort_unstable();
            threads.dedup();
        }
        c.pending_reads.push_back(ManualRead {
            team: c.team.clone(),
            stamp,
            threads,
        });
        self.run_manual_read()
    }
    fn run_manual_read(&mut self) {
        if self.running("sidebar-read") {
            return;
        }
        let Some(a) = self.api.clone() else { return };
        let uid = self.chat.me.id.clone();
        while let Some(item) = self.chat.pending_reads.pop_front() {
            if item.team != self.chat.team || !self.chat.members.contains_key(&item.stamp.channel) {
                continue;
            }
            self.run("sidebar-read", async move {
                let id = &item.stamp.channel;
                let result = match a
                    .command(&item.team, &uid, &Command::ReadChannels(vec![id.clone()]))
                    .await
                {
                    Ok(_) => Ok(()),
                    Err(Error::Missing | Error::Rejected(405)) => a.view_time(id).await.map(|_| ()),
                    Err(e) => Err(e),
                };
                let mut threads = Ok(());
                if result.is_ok() {
                    for (root, at) in &item.threads {
                        threads = a.read_thread(&item.team, root, actions::thread_cursor(*at, false)).await;
                        if threads.is_err() {
                            break;
                        }
                    }
                }
                Ok(Reply::ManualRead(item, result, threads))
            });
            break;
        }
    }
    pub(super) fn finish_manual_read(
        &mut self,
        item: ManualRead,
        result: Result<()>,
        threads: Result<()>,
    ) {
        let stamp = item.stamp;
        if item.team == self.chat.team {
            if let Err(e) = result {
                self.error("sidebar-read", e)
            } else {
                if self.chat.pinned(&stamp.channel) {
                    self.chat.manual_side_unread = None;
                }
                if self.chat.current == stamp.channel && self.chat.epoch == stamp.epoch {
                    self.chat.keep_unread=false;
                    self.chat.navigator.read_through(stamp.at, threads.is_ok());
                    if self.chat.extra.unread <= stamp.at {
                        self.chat.extra.unread = 0;
                    }
                }
                if !item.threads.is_empty() {
                    self.tracked();
                }
                self.viewed(stamp, Ok(None));
                if let Err(e) = threads {
                    self.error("sidebar-read", e)
                }
                self.list_at
                    .get_or_insert(Instant::now() + Duration::from_millis(450));
                self.ctx.request_repaint();
            }
        }
        self.run_manual_read();
    }
    pub fn began_reading(&mut self) {
        self.checkpoint();
        let c = &mut self.chat;
        c.reading.opened = c.activity(&c.current);
        c.reading.last = None;
        c.reading.attempts = 0;
        c.reading.retry = None;
    }
    pub(super) fn mark_read(&mut self, bottom_seen: bool) {
        let Some(a) = self.api.clone() else { return };
        let c = &self.chat;
        if !self.foreground || c.keep_unread || self.running("sidebar-unread")
            || c.parked_chat
            || c.guard_read
            || c.extra.context
            || c.loading
            || !c.reading.loaded
            || c.reading.check.blocked()
            || (c.history_failed && c.feed.before.is_some() && c.feed.posts.is_empty())
            || self.running("view")
            || self.paused
        {
            return;
        }
        let Some(mut stamp) = c.activity(&c.current) else {
            return;
        };
        let Some(ch) = c.active() else { return };
        let tail = c.feed.posts.last().map_or(0, |p| p.create_at);
        // Presentation always separates replies outside flat DMs, including
        // servers without CRT. A deleted tail can still own the server timestamp.
        let required = tail_edge(ch, c.inline_channel(ch));
        let current_page = c.reading.fetched.as_ref().is_some_and(|page| {
            page.channel == stamp.channel
                && page.epoch == stamp.epoch
                && page.at >= stamp.at
                && page.total >= stamp.total
                && page.roots >= stamp.roots
        });
        let covered = tail >= required && (required > 0 || stamp.at <= tail);
        // A request-start snapshot is not a receipt for a newer root.
        // Fall back to metadata only on servers without a root timestamp.
        if !((current_page && required == 0)
            || covered
            || c.feed
                .markers(None, c.inline_channel(ch))
                .any(|at| at >= required.max(1)))
        {
            return;
        }
        stamp.at = stamp.at.max(tail);
        // Do not mark new arrivals above a restored scroll position or after
        // a background load. /view cannot be backdated to a previous snapshot.
        if !bottom_seen
            && !c
                .reading
                .opened
                .as_ref()
                .is_some_and(|s| s.epoch == stamp.epoch && s.at >= stamp.at
                    && s.total >= stamp.total && s.roots >= stamp.roots)
        {
            return;
        }
        let unread = c.unread_count(ch) > 0;
        let r = &mut self.chat.reading;
        if r.last.as_ref().is_some_and(|known| {
            known.at >= stamp.at && known.epoch == stamp.epoch
                && known.total >= stamp.total && known.roots >= stamp.roots
        }) {
            // A delayed membership snapshot can restore a nonzero count without
            // changing channel totals. Only repair it while the tail is visible.
            if !bottom_seen || !unread { return }
            if let Some(wait) = r.acknowledged.and_then(|at| Duration::from_secs(15).checked_sub(at.elapsed())) {
                self.ctx.request_repaint_after(wait);
                return;
            }
        }
        // Terminal failures have no retry deadline. After the initial burst a
        // transient error permits one probe per minute at a visible unread tail.
        if r.attempts >= 4 && (!unread || !bottom_seen || r.retry.is_none()) {return}
        if let Some(t) = r.retry.and_then(|t| t.checked_duration_since(Instant::now())) {
            self.ctx.request_repaint_after(t);
            return;
        }
        self.run("view", async move {
            let result = a.view_time(&stamp.channel).await;
            Ok(Reply::Viewed(stamp, result))
        });
    }
    pub(super) fn viewed(&mut self, stamp: Snapshot, result: Result<Option<i64>>) {
        let same = stamp.epoch == self.chat.epoch && self.chat.current == stamp.channel;
        match result {
            Err(e @ (Error::Expired | Error::Terms | Error::Unauthorized)) => {
                self.error("view", e);
                return;
            }
            Err(_) | Ok(Some(i64::MIN..=-1)) => {
                if same {
                    self.retry_view(&result)
                }
                return;
            }
            Ok(Some(t)) if t < stamp.at => {
                if same {
                    self.retry_view(&result)
                }
                return;
            }
            _ => {}
        }
        let Some(channel) = self.chat.channels.iter().find(|v| v.id == stamp.channel) else {
            return;
        };
        let Some(m) = self.chat.members.get_mut(&stamp.channel) else {
            return;
        };
        let latest = channel.last_post_at <= stamp.at
            && channel.total_msg_count <= stamp.total
            && channel.total_msg_count_root <= stamp.roots;
        // Only absorb what had been present at request time, even if the server
        // returned a later wall clock or a newer post arrived during the request.
        if latest || stamp.at >= m.last_viewed_at {
            m.msg_count = m.msg_count.max(stamp.total.min(channel.total_msg_count));
            m.msg_count_root = m
                .msg_count_root
                .max(stamp.roots.min(channel.total_msg_count_root));
            if latest {
                m.mention_count = 0;
                if let Some(n) = &mut m.mention_count_root {
                    *n = 0
                }
            } else if m.last_viewed_at < stamp.at {
                m.mention_count = (m.mention_count - stamp.mentions).max(0);
                if let Some(n) = &mut m.mention_count_root {
                    *n = (*n - stamp.root_mentions).max(0)
                }
            }
            m.last_viewed_at = m.last_viewed_at.max(stamp.at);
        }
        if same {
            self.receipts.viewed(&stamp.channel, stamp.at);
            self.chat.reading = Reading {
                loaded: true,
                fetched: self.chat.reading.fetched.take(),
                check: std::mem::take(&mut self.chat.reading.check),
                acknowledged: Some(Instant::now()),
                last: Some(stamp),
                ..Default::default()
            };
        }
        // A members snapshot requested before this acknowledgement is stale.
        if self.running("channels") {
            self.cancel("channels");
            self.channels();
        }
    }
    fn retry_view(&mut self, result: &Result<Option<i64>>) {
        let r = &mut self.chat.reading;
        r.attempts = r.attempts.saturating_add(1).min(4);
        r.retry=None;
        if matches!(result, Err(e) if !e.uncertain() && !matches!(e,Error::Rate(_))) {
            r.attempts=4;
            return;
        }
        let seconds = [1,4,15,60][r.attempts as usize-1];
        let seconds = match result {
            Err(Error::Rate(s)) => (*s).max(seconds),
            _=>seconds,
        };
        let d = Duration::from_secs(seconds.clamp(1,3600));
        r.retry=Some(Instant::now()+d);
        self.ctx.request_repaint_after(d);
        if r.attempts == 4 {
            self.list_at.get_or_insert(Instant::now()+Duration::from_millis(650));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Controller {
        let mut s = Controller::new(Default::default(), false);
        s.isolated = true;
        s.chat.me.id = "user".into();
        s.chat.current = "room".into();
        s.chat.channels.push(Channel {
            id: "room".into(),
            kind: "D".into(),
            name: "user__other".into(),
            ..Default::default()
        });
        s.chat.members.insert(
            "room".to_owned(),
            Membership {
                channel_id: "room".into(),
                mention_count_root: Some(0),
                ..Default::default()
            },
        );
        s.chat.extra.crt = true;
        s
    }
    fn item(id: &str, at: i64, root: &str) -> Post {
        Post {
            id: id.into(),
            channel_id: "room".into(),
            user_id: "other".into(),
            create_at: at,
            message: id.into(),
            root_id: root.into(),
            ..Default::default()
        }
    }
    #[test]
    fn current_session_list_can_overtake_either_side_of_page() {
        for order in 0..3 {
            let mut s = session();
            s.foreground = true;
            s.chat.current = "room".into();
            let set_list = |s: &mut Controller, n| {
                let mut ch = s.chat.channels[0].clone();
                ch.kind = "O".into();
                ch.last_root_post_at = n;
                ch.last_post_at = n;
                ch.total_msg_count_root = n;
                ch.total_msg_count = n;
                let members = vec![Membership { channel_id: "room".into(), ..Default::default() }];
                s.apply(Reply::Channels(String::new(), vec![ch], Some(members)));
            };
            let deliver = |s: &mut Controller, n| {
                let posts = (1..=n).map(|k| item(&k.to_string(), k, "")).collect();
                s.apply(Reply::RawPage("room".into(), WindowPage { posts, ..Default::default() }));
            };
            // 0 = list already newer at GET start, 1 = list during GET, 2 = list after GET.
            set_list(&mut s, if order == 0 { 8 } else { 2 });
            s.began_reading();
            s.chat.loading = true;
            s.chat.feed.begin_refresh();
            s.chat.reading.fetching = s.chat.activity("room");
            s.chat.check_main_tail(0);
            if order == 1 { set_list(&mut s, 8); }
            deliver(&mut s, 2);
            if order == 2 { set_list(&mut s, 8); }
            assert!(s.chat.reading.check.blocked());
            push(&mut s, item("9", 9, ""));
            s.api = Some(Api::new("http://127.0.0.1:1").unwrap());
            s.mark_read(true);
            assert!(!s.running("view"), "late socket post hides the gap in order {order}");
            s.api = None;
            deliver(&mut s, 9);
            assert_eq!(s.chat.feed.posts.len(), 9);
            assert!(!s.chat.reading.check.blocked());
        }
    }

    #[test]
    fn empty_partial_page_cannot_certify_read_or_loop_on_deleted_tail() {
        let mut s = active_room();
        let key = s.chat.current.clone();
        s.chat.reading.fetching = s.chat.activity(&key);
        s.chat.feed = Timeline::default();
        s.apply(Reply::RawPage(key, WindowPage {
            before: Some("older".into()), ..Default::default()
        }));
        s.mark_read(true);
        assert!(s.chat.history_failed && !s.running("view"));
        let now = Instant::now() + Duration::from_secs(2);
        assert!(s.chat.reading.check.probe(now, &s.ctx));
        for _ in 0..10 {
            s.chat.check_main_tail(0);
            assert!(!s.chat.reading.check.probe(now, &s.ctx));
        }
        s.chat.feed.mark("one", 100, "");
        s.chat.check_main_tail(0);
        assert!(!s.chat.reading.check.blocked());
    }

    #[test]
    fn a_cached_live_tail_does_not_hide_a_gap_when_reopened() {
        let mut page = Timeline::default();
        page.page(vec![item("first", 1, "")]);
        let ch = Channel { last_post_at: 2, total_msg_count_root: 2,
            total_msg_count: 2, ..Default::default() };
        let mut check = TailCheck::default();
        check.observe_page(&mut page, false, tail_edge(&ch, false), 1);
        assert!(check.blocked());
        page.upsert(item("third", 3, ""));
        let mut reopened = TailCheck::default();
        reopened.observe_page(&mut page, false, 3, 1);
        assert!(reopened.blocked());
        let ctx = egui::Context::default();
        let at = Instant::now() + Duration::from_secs(1);
        assert!(reopened.probe(at, &ctx));
        assert!(!reopened.probe(at, &ctx));
        assert!(reopened.probe(at + Duration::from_secs(3), &ctx));
        reopened.observe_page(&mut page, false, 3, 3);
        assert!(!reopened.blocked() && page.missing_tail == 0);
    }

    #[test]
    fn pinned_chat_and_thread_require_their_own_confirmation() {
        let mut s = session();
        let id = "other".to_owned();
        s.chat.channels.push(Channel {
            id: id.clone(), kind: "O".into(), last_root_post_at: 8, last_post_at: 8,
            ..Default::default()
        });
        s.chat.split.id = id.clone();
        let mut first = item("b2", 2, "");
        first.channel_id.clone_from(&id);
        s.chat.extra.cache.entry(id.clone()).or_default().page(vec![first]);
        s.chat.check_side_tail(2);
        s.chat.panel = Panel::Thread("thread".into());
        s.chat.extra.tracked.push(serde_json::from_value(serde_json::json!({
            "id":"thread","last_reply_at":8,"unread_replies":6
        })).unwrap());
        s.chat.results = vec![item("reply", 2, "thread")];
        s.chat.check_thread_tail(2);
        assert!(s.chat.split.check.blocked() && s.chat.thread_ui.check.blocked());
        s.chat.results.push(item("late", 9, "thread"));
        s.chat.check_thread_tail(0);
        assert!(s.chat.thread_ui.check.blocked());
        assert_eq!(s.chat.thread_cursor_before_gap("thread").unwrap().create_at, 2);
        s.chat.check_thread_tail(8);
        assert!(!s.chat.thread_ui.check.blocked() && s.chat.split.check.blocked());
        s.chat.extra.cache.get_mut(&id).unwrap().mark("gone", 8, "");
        s.chat.check_side_tail(0);
        assert!(!s.chat.split.check.blocked());
    }

    fn active_room()->Controller{
 let mut s=session();
 s.api=Some(Api::new("http://127.0.0.1:1").unwrap());
 push(&mut s,item("one",100,""));
 s.chat.reading.loaded=true;
 s.foreground=true;
 s
}
#[test]
fn live23_retry_after_network_recovers(){
 let mut s=active_room();
 for _ in 0..4{s.viewed(s.chat.activity("room").unwrap(),Err(Error::Network));}
 s.mark_read(true);
 assert!(!s.running("view"),"respect the backoff");
 s.chat.reading.retry=Some(Instant::now()-Duration::from_secs(1));
 s.mark_read(false);
 assert!(!s.running("view"),"reading older messages");
 s.mark_read(true);
 assert!(s.running("view"),"visible messages can recover without reopening");
}
#[test]
fn live23_stale_members_after_view(){
 let mut s=active_room();
 let stamp=s.chat.activity("room").unwrap();
 s.viewed(stamp,Ok(Some(100)));
 s.chat.reading.acknowledged=Some(Instant::now()-Duration::from_secs(60));
 let channels=s.chat.channels.clone();
 s.apply(Reply::Channels(String::new(),channels,Some(vec![Membership{
 channel_id:"room".into(),mention_count:1,mention_count_root:Some(1),..Default::default()
 }])));
 s.mark_read(false);
 assert!(!s.running("view"));
 s.mark_read(true);
 assert!(s.running("view")||s.chat.unread_count(s.chat.active().unwrap())==0,
 "a stale list must not leave the badge stuck");
}
#[test]
fn live23_older_page_failure_keeps_loaded_tail(){
 let mut s=active_room();
 s.chat.feed.before=Some("older".into());
 s.error("page",Error::Network);
 assert!(s.chat.history_failed);
 s.mark_read(true);
 assert!(s.running("view"),"older history error must not block reading the visible tail");
}
#[test]
fn live23_retry_respects_manual_unread_and_background(){
 let mut s=active_room();
 s.foreground=false;s.mark_read(true);assert!(!s.running("view"));
 s.foreground=true;s.chat.keep_unread=true;s.mark_read(true);assert!(!s.running("view"));
 s.chat.keep_unread=false;s.chat.extra.context=true;s.mark_read(true);assert!(!s.running("view"));
 s.chat.extra.context=false;s.chat.reading.loaded=false;s.mark_read(true);assert!(!s.running("view"));
 s.chat.reading.loaded=true;s.mark_read(true);assert!(s.running("view"));
}
fn push(s: &mut Controller, p: Post) {
        s.live_event(Event::Post(Box::new(p), true));
    }
    #[test]
    fn beta21_unread_and_moderation_scope(){
        let mut s=session();
        let c=&mut s.chat;
        c.channels[0].total_msg_count_root=8;
        c.channels[0].total_msg_count=8;
        let m=c.members.get_mut("room").unwrap();
        m.msg_count=8;m.msg_count_root=8;m.scheme_admin=true;
        m.notify_props=serde_json::json!({"desktop":"none"});
        assert!(!c.moderate("room"));
        c.channels[0].kind="P".into();assert!(c.moderate("room"));
        c.members.get_mut("room").unwrap().scheme_admin=false;
        assert!(!c.moderate("room"));
        let m=||Membership{channel_id:"room".into(),msg_count:7,msg_count_root:7,last_viewed_at:20,..Default::default()};
        s.finish_unread("other".into(),m());assert!(!s.chat.keep_unread);
        s.finish_unread(s.chat.team.clone(),m());
        assert_eq!(s.chat.unread_count(&s.chat.channels[0]),1);
        assert!(s.chat.keep_unread);
        assert_eq!(s.chat.members["room"].notify_props["desktop"],"none");
    }
    #[test]
    fn sidebar_hidden_reply_and_late_view_preserve_new_mention() {
        for late in [true, false] {
            let mut s = session();
            push(&mut s, item("A", 10, ""));
            s.live_event(Event::Mention("B".into()));
            push(&mut s, item("B", 11, "A"));
            s.chat.extra.unread_threads = 1;
            assert_eq!(
                s.chat.preview_post(s.chat.active().unwrap()).unwrap().id,
                "B" // D previews include replies even if the feed is collapsed.
            );
            assert_eq!(s.chat.row_time(s.chat.active().unwrap()), 11);
            assert!(!s.chat.feed.posts.iter().any(|p| p.id == "B"));
            let stamp = s.chat.activity("room").unwrap();
            if !late {
                s.viewed(stamp.clone(), Ok(Some(11)));
                assert_eq!(s.chat.unread_count(s.chat.active().unwrap()), 0);
            }
            s.chat.current = "other room".into();
            s.live_event(Event::Mention("C".into()));
            push(&mut s, item("C", 12, ""));
            if late {
                s.viewed(stamp, Ok(Some(12)));
            }
            let ch = s.chat.active().unwrap_or(&s.chat.channels[0]);
            assert_eq!(s.chat.unread_count(ch), 1);
            assert_eq!(s.chat.mentions(ch), 1);
            assert_eq!(s.chat.thread_unread(), 1);
            assert_eq!(s.chat.preview_post(ch).unwrap().message, "C");
        }
    }
    #[test]
    fn sidebar_non_direct_reply_keeps_root_regardless_of_dm_mode() {
        for kind in ["G", "O", "P"] {
            for inline in [false, true] {
                let mut s = session();
                s.chat.channels[0].kind = kind.into();
                s.chat.inline_dm = inline;
                push(&mut s, item("A", 10, ""));
                push(&mut s, item("B", 11, "A"));
                let ch = s.chat.active().unwrap();
                assert_eq!(s.chat.row_time(ch), 10);
                assert_eq!(s.chat.preview_post(ch).unwrap().id, "A");
                assert!(!s.chat.feed.posts.iter().any(|p| p.id == "B"));
            }
        }
    }
    #[test]
    fn sidebar_edit_delete_duplicate_mode_and_access_loss() {
        let mut s = session();
        s.chat.inline_dm = true;
        push(&mut s, item("A", 10, ""));
        push(&mut s, item("B", 11, "A"));
        let mut edited = item("B", 11, "A");
        edited.message = "new".into();
        edited.update_at = 15;
        s.live_event(Event::Post(Box::new(edited), false));
        push(&mut s, item("B", 11, "A"));
        push(&mut s, item("past", 9, ""));
        assert_eq!(
            s.chat.preview_post(&s.chat.channels[0]).unwrap().message,
            "new"
        );
        s.chat.deleted("room", "B");
        push(&mut s, item("B", 11, "A"));
        assert_eq!(s.chat.preview_post(&s.chat.channels[0]).unwrap().id, "A");
        s.chat.remove("room");
        assert!(s.chat.extra.snippets.is_empty());
    }
    #[test]
    fn sidebar_manual_failure_and_concurrent_post() {
        let mut s = session();
        push(&mut s, item("one", 10, ""));
        let stamp = s.chat.activity("room").unwrap();
        let item_read = || ManualRead {
            team: String::new(),
            stamp: stamp.clone(),
            threads: Vec::new(),
        };
        s.finish_manual_read(item_read(), Err(Error::Network), Ok(()));
        assert_eq!(s.chat.unread_count(s.chat.active().unwrap()), 1);
        push(&mut s, item("two", 11, ""));
        s.finish_manual_read(item_read(), Ok(()), Ok(()));
        assert_eq!(s.chat.unread_count(s.chat.active().unwrap()), 1);
        assert_eq!(s.chat.members["room"].last_viewed_at, 10);
    }
    #[test]
    fn deleted_tail_read_and_thread_scope() {
        let mut s = session();
        push(&mut s, item("first", 10, ""));
        push(&mut s, item("removed", 12, ""));
        s.chat.results.push(item("reply", 13, "first"));
        s.live_event(Event::Deleted("room".into(), "removed".into()));
        s.live_event(Event::Deleted("room".into(), "reply".into()));
        assert_eq!(s.chat.feed.posts.len(), 1);
        assert_eq!(s.chat.feed.markers(None, false).collect::<Vec<_>>(), [12]);
        assert_eq!(
            s.chat
                .feed
                .markers(Some("first"), false)
                .collect::<Vec<_>>(),
            [13]
        );
        assert_eq!(s.chat.feed.markers(None, true).count(), 2);
        let before = Membership {
            channel_id: "room".into(),
            mention_count_root: Some(0),
            ..Default::default()
        };
        let ack = s.chat.activity("room").unwrap();
        s.viewed(ack, Ok(Some(13)));
        s.apply(Reply::Channels(
            String::new(),
            s.chat.channels.clone(),
            Some(vec![before]),
        ));
        assert_eq!(s.chat.unread_count(s.chat.active().unwrap()), 0);
        push(&mut s, item("later", 14, ""));
        assert_eq!(s.chat.unread_count(s.chat.active().unwrap()), 1);
    }
    #[test]
    fn sidebar_member_timeout_old_list_and_reconnect() {
        let mut s = session();
        push(&mut s, item("A", 10, ""));
        let old = s.chat.channels.clone();
        let snapshot = s.chat.members.remove("room").unwrap();
        s.chat.members.insert(
            "room".to_string(),
            Membership {
                channel_id: "room".into(),
                ..Default::default()
            },
        );
        s.live_event(Event::Mention("C".into()));
        push(&mut s, item("C", 12, ""));
        s.apply(Reply::Channels(String::new(), old, Some(vec![snapshot])));
        assert_eq!(s.chat.mentions(&s.chat.channels[0]), 1);
        assert_eq!(s.chat.channels[0].last_post_at, 12);
        s.apply(Reply::Channels(
            String::new(),
            s.chat.channels.clone(),
            None,
        ));
        assert_eq!(s.chat.mentions(&s.chat.channels[0]), 1);
        s.refresh_connection();
        assert!(s.chat.extra.snippets.is_empty());
        s.apply(Reply::Channels(
            String::new(),
            s.chat.channels.clone(),
            Some(vec![Membership {
                channel_id: "room".into(),
                ..Default::default()
            }]),
        ));
        assert_eq!(
            s.chat.preview_post(&s.chat.channels[0]).unwrap().message,
            "C"
        );
        s.refresh_connection();
        s.apply(Reply::Channels(String::new(), vec![], Some(vec![])));
        assert!(s.chat.extra.snippets.is_empty());
    }
    #[test]
    fn sidebar_view_failure_limited_and_plain_channel() {
        let mut s = session();
        s.chat.extra.crt = false;
        push(&mut s, item("A", 10, ""));
        let stamp = s.chat.activity("room").unwrap();
        for _ in 0..4 {
            s.viewed(stamp.clone(), Err(Error::Network));
        }
        assert_eq!(s.chat.reading.attempts, 4);
        assert_eq!(s.chat.unread_count(&s.chat.channels[0]), 1);
        s.began_reading();
        assert_eq!(s.chat.reading.attempts, 0);
        s.viewed(stamp, Ok(Some(10)));
        assert_eq!(s.chat.unread_count(&s.chat.channels[0]), 0);
    }
}
