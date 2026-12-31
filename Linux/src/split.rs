//! Secondary conversation. No second login, socket, or independent store of posts.
use super::*;

pub enum Next {
    Pins,
    Members,
    Swap,
}
#[derive(Default)]
pub struct Pin {
    pub next: Option<Next>,
    pub previous: Vec<String>,
    pub return_to: Option<String>,
    pub restore_panel: bool,
    pub id: String,
    team: String,
    owner: String,
    session: u64,
    pub token: u64,
    pub loaded: bool,
    pub reconnecting: bool,
    pub advancing: bool,
    pub(super) during_fetch: TailEvents,
    pub(super) check: reading::TailCheck,
    pub error: Option<Error>,
    pub tail: bool,
    pub focus: bool,
    pub closing: bool,
    pub preview: bool,
    pub last_visible_frame: Option<u64>,
    pub read_attempt: Option<(i64, Instant)>,
}

impl Chat {
    pub fn side_candidate(&self, id: &str) -> bool {
        !id.is_empty()
            && !id.contains(':')
            && self.members.contains_key(id)
            && self.channels.iter().any(|ch| {
                ch.id == id
                    && ch.delete_at == 0
                    && (ch.team_id.is_empty() || ch.team_id == self.team)
            })
    }
    pub fn pinned(&self, id: &str) -> bool {
        let p = &self.split;
        p.id == id
            && p.team == self.team
            && p.owner == self.me.id
            && p.session == self.drag_nonce
            && self.side_candidate(id)
    }
}
impl Controller {
    pub fn unpin_side(&mut self) {
        self.cancel("split-page");
        self.chat.split = Default::default();
    }
    pub fn pin_side(&mut self, id: String) {
        if !self.chat.side_candidate(&id) {
            return;
        }
        if self.chat.pinned(&id) {
            self.chat.split.closing = false;
            return;
        }
        let mut history = std::mem::take(&mut self.chat.split.previous);
        if self.chat.pinned(&self.chat.split.id) {
            history.push(self.chat.split.id.clone());
            if history.len() > 16 {
                history.remove(0);
            }
        }
        self.unpin_side();
        let c = &mut self.chat;
        c.split = Pin {
            previous: history,
            id,
            team: c.team.clone(),
            owner: c.me.id.clone(),
            session: c.drag_nonce,
            token: rand::random(),
            ..Default::default()
        };
    }
    pub fn previous_side(&mut self) {
        while let Some(prev) = self.chat.split.previous.pop() {
            if self.chat.side_candidate(&prev) && prev != self.chat.split.id {
                let history = std::mem::take(&mut self.chat.split.previous);
                self.pin_side(prev);
                self.chat.split.previous = history;
                break;
            }
        }
    }
    pub fn side_page(&mut self, older: bool) {
        self.side_fetch(older, false)
    }
    pub fn side_newer(&mut self) {
        self.side_fetch(false, true)
    }
    fn side_fetch(&mut self, older: bool, forward: bool) {
        if self.running("split-page") || self.paused {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let c = &mut self.chat;
        let id = c.split.id.clone();
        if !c.pinned(&id) || id == c.current || c.split.closing {
            return;
        }
        let crt = !c.inline(&id);
        if !c.extra.cache.contains_key(&id) && c.extra.cache.len() >= 4 {
            c.extra.cache.clear();
        }
        if !older && !forward {
            c.extra.cache.entry(id.clone()).or_default();
            c.check_side_tail(0);
            c.split.check.begin();
        }
        let t = c.extra.cache.entry(id.clone()).or_default();
        if !older && !forward {
            t.begin_refresh();
            c.split.loaded = false;
        }
        c.split.advancing = forward;
        c.split.during_fetch = Default::default();
        let before = if forward {
            let Some(edge) = t.newer.clone() else { return };
            Some(edge)
        } else if older {
            let Some(edge) = t.before.clone() else { return };
            Some(edge)
        } else {
            None
        };
        let token = c.split.token;
        c.split.error = None;
        self.run("split-page", async move {
            let result = api.window_page(&id, before.as_deref(), forward, crt).await;
            Ok(Reply::SplitPage(token, id, older, result))
        });
    }
    pub(super) fn accept_side(
        &mut self,
        token: u64,
        id: String,
        older: bool,
        result: Result<WindowPage>,
    ) {
        let c = &mut self.chat;
        if !c.pinned(&id) || token != c.split.token || id == c.current {
            return;
        }
        let mut page = match result {
            Err(e @ (Error::Forbidden | Error::Missing | Error::Unauthorized | Error::Expired)) => {
                c.extra.cache.remove(&id);
                c.extra.snippets.remove(&id);
                c.preview.forget(&id);
                c.split = Default::default();
                if c.peek.as_ref().is_some_and(|p| p.id == id) {
                    self.close_peek();
                }
                self.cancel("previews");
                self.error = Some(e);
                return;
            }
            Err(e) => {
                if !older && !c.split.advancing { c.split.check.failed(e); }
                c.split.error = Some(e);
                return;
            }
            Ok(p) => p,
        };
        if !older && !c.split.advancing {
            c.split.check.retry_error = None;
        }
        let delivered = page.posts.iter().filter(|p| p.channel_id == id
            && (p.root_id.is_empty() || c.inline(&id))).map(|p| p.create_at).max().unwrap_or_default();
        let at_tail = c.split.advancing && page.after.is_none();
        if c.split.during_fetch.finish(&mut page.posts, at_tail) {
            // More than one full page arrived in flight. Fetch a fresh
            // tail instead of letting read_side accept a gap.
            c.split.advancing = false;
            c.split.loaded = false;
            return;
        }
        page.posts.retain(|p| p.channel_id == id);
        c.clean_page(&mut page.posts);
        if !c.inline(&id) {
            page.posts.retain(|p| p.root_id.is_empty());
        }
        c.reconcile(&page.posts);
        let t = c.extra.cache.entry(id.clone()).or_default();
        if older {
            t.before = page.before.filter(|edge| Some(edge) != t.before.as_ref());
        } else if c.split.advancing {
            t.newer = page.after.filter(|edge| Some(edge) != t.newer.as_ref());
        } else {
            c.split.check.guard_refresh(t, &page.posts);
            t.prepare_recent(&page.posts, page.before);
        }
        for pos in c.removals.for_channel(&id) {
            t.mark(&pos.id, pos.create_at, &pos.root_id);
        }
        if t.merge_window(page.posts, older) && older {
            t.newer = t.posts.last().map(|p| p.id.clone());
        }
        c.split.advancing = false;
        c.split.loaded = true;
        if !older {
            let terminal = t.newer.is_none() && (delivered > 0 || t.before.is_none());
            c.check_side_tail(delivered);
            c.split.check.finish_page(delivered, terminal);
        }
        c.split.error = None;
        self.replay_reactions();
        self.profiles();
    }
}
pub struct Peek {
    pub id: String,
    pub token: u64,
    pub posts: Vec<Post>,
    pub failed: bool,
    pub session: u64,
    // Preserve events racing the GET, without restoring cached posts the server removed.
    live: Vec<Post>,
    // Edits can precede the first page. They may update a row, never create one.
    edits: Vec<Post>,
}
impl Peek {
    pub(super) fn receive(&mut self, p: &Post, new: bool, pending: bool) {
        if self.failed || p.channel_id != self.id || p.delete_at != 0 { return; }
        if pending {
            let buffer = if new { &mut self.live } else { &mut self.edits };
            if let Some(old) = buffer.iter_mut().find(|old| old.id == p.id) {
                if old.update_at <= p.update_at { *old = p.clone(); }
            } else {
                if buffer.len() >= PAGE { buffer.remove(0); }
                buffer.push(p.clone());
            }
        }
        if let Some(old) = self.posts.iter_mut().find(|old| old.id == p.id) {
            if old.update_at <= p.update_at { *old = p.clone(); }
        } else if new {
            let at = self.posts.partition_point(|v| (v.create_at, &v.id) < (p.create_at, &p.id));
            self.posts.insert(at, p.clone());
            if self.posts.len() > PAGE { self.posts.remove(0); }
        }
    }
    pub(super) fn remove_post(&mut self, id: &str) {
        self.posts.retain(|p| p.id != id);
        self.live.retain(|p| p.id != id);
        self.edits.retain(|p| p.id != id);
    }
}
impl Controller {
    pub fn close_peek(&mut self) {
        self.cancel("peek");
        self.chat.peek = None;
    }
    pub fn start_peek(&mut self, id: String) {
        if !self.chat.side_candidate(&id) || self.paused {
            return;
        }
        self.close_peek();
        let c = &mut self.chat;
        let token = rand::random();
        let cached = if id == c.current && !c.extra.context {
            Some(&c.feed)
        } else {
            c.extra.cache.get(&id)
        };
        let posts = cached
            .map(|t| t.posts[t.posts.len().saturating_sub(PAGE)..].to_vec())
            .unwrap_or_default();
        let fresh = cached.is_some_and(|t| t.has_page() && t.newer.is_none()) && posts.last().is_some_and(|p| {
            c.channels
                .iter()
                .find(|ch| ch.id == id)
                .is_some_and(|ch| p.create_at >= ch.last_post_at)
        });
        let live = if cached.is_some_and(|t| !t.has_page()) && self.api.is_some() {
            posts.clone()
        } else {
            Vec::new()
        };
        c.peek = Some(Peek {
            id: id.clone(),
            token,
            posts,
            failed: false,
            session: c.drag_nonce,
            live,
            edits: Vec::new(),
        });
        let crt = !c.inline(&id);
        self.peek_profiles();
        if fresh {
            return;
        }
        if let Some(api) = self.api.clone() {
            self.run("peek", async move {
                let result = api.window_page(&id, None, false, crt).await;
                Ok(Reply::Peek(token, id, result))
            })
        }
    }
    fn peek_profiles(&mut self) {
        let c = &mut self.chat;
        if let Some(peek) = &c.peek {
            c.pending_profiles.extend(peek.posts.iter()
                .map(|p| &p.user_id)
                .filter(|id| id.len() == 26 && !c.users.contains_key(*id))
                .cloned());
        }
        if !self.chat.pending_profiles.is_empty() {
            self.profiles();
        }
    }

    pub(super) fn finish_peek(&mut self, token: u64, id: String, result: Result<WindowPage>) {
        let c = &mut self.chat;
        if !c.side_candidate(&id) {
            return;
        }
        let inline = c.inline(&id);
        let Some(p) = c
            .peek
            .as_mut()
            .filter(|p| p.token == token && p.id == id && p.session == c.drag_nonce)
        else {
            return;
        };
        match result {
            Ok(mut page) => {
                let deleted: HashSet<_> = page.posts.iter()
                    .filter(|v| v.delete_at > 0 && v.channel_id == id)
                    .map(|v| v.id.clone()).collect();
                page.posts.retain(|v| {
                    v.channel_id == id
                        && (inline || v.root_id.is_empty())
                        && v.delete_at == 0
                        && !deleted.contains(&v.id) && !c.removals.contains(&v.id)
                });
                let mut batch = Timeline::default();
                batch.page(page.posts);
                for event in p.live.drain(..) {
                    if !deleted.contains(&event.id) && !c.removals.contains(&event.id) { batch.upsert(event); }
                }
                for edit in p.edits.drain(..) {
                    if batch.posts.iter().any(|row| row.id == edit.id) {
                        batch.upsert(edit);
                    }
                }
                let start = batch.posts.len().saturating_sub(PAGE);
                p.posts = batch.posts.split_off(start);
                self.peek_profiles();
            }
            Err(e) => {
                p.live.clear();
                p.edits.clear();
                p.failed = true;
                if matches!(
                    e,
                    Error::Missing | Error::Unauthorized | Error::Forbidden | Error::Expired
                ) {
                    p.posts.clear();
                    // A retry must never paint a denied snapshot, even for
                    // one frame while the next request is in flight.
                    c.extra.cache.remove(&id);
                    c.extra.snippets.remove(&id);
                    c.preview.forget(&id);
                    if c.current == id {
                        c.feed = Timeline::default();
                        c.reading = Default::default();
                        c.history_failed = true;
                        c.loading = false;
                        self.cancel("page");
                    }
                    self.cancel("previews");
                    if self.chat.split.id == id {
                        self.unpin_side();
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn denied_preview_cannot_reopen_from_cache() {
        let mut s = Controller::new(egui::Context::default(), false);
        s.isolated = true;
        let id = "b".repeat(26);
        s.chat.channels.push(Channel { id: id.clone(), last_post_at: 2, ..Default::default() });
        s.chat.members.insert(id.clone(), Membership { channel_id: id.clone(), ..Default::default() });
        let post = Post { channel_id: id.clone(), user_id: "u".repeat(26),
            create_at: 1, id: "x".repeat(26), ..Default::default() };
        s.chat.extra.cache.entry(id.clone()).or_default().page(vec![post]);
        s.start_peek(id.clone());
        assert!(s.chat.pending_profiles.contains(&"u".repeat(26)));
        let token = s.chat.peek.as_ref().unwrap().token;
        s.finish_peek(token, id.clone(), Err(Error::Forbidden));
        s.start_peek(id.clone());
        assert!(s.chat.peek.as_ref().unwrap().posts.is_empty());
        assert!(!s.chat.extra.cache.contains_key(&id));
        assert!(s.suspend_native() && s.chat.peek.is_none());
    }

    #[test]
    fn preview_merge_keeps_live_edits_and_never_resurrects_deletions() {
        let mut s = Controller::new(egui::Context::default(), false);
        let id = "b".repeat(26);
        s.chat.channels.push(Channel { id: id.clone(), ..Default::default() });
        s.chat.members.insert(id.clone(), Membership { channel_id: id.clone(), ..Default::default() });
        let item = |n: i64| Post {
            channel_id: id.clone(), id: format!("{n:026}"), create_at: n,
            update_at: n, message: n.to_string(), ..Default::default()
        };
        s.chat.extra.cache.entry(id.clone()).or_default().page(vec![item(1),item(2)]);
        s.start_peek(id.clone());
        let peek = s.chat.peek.as_mut().unwrap();
        let token = peek.token;
        let mut edit = item(2);
        edit.message = "edited".into();
        edit.update_at = 12;
        peek.receive(&edit, false, true);
        peek.receive(&item(3), true, true);
        peek.receive(&item(4), true, true);
        let mut deleted = item(3);
        deleted.delete_at = 13;
        s.finish_peek(token, id.clone(), Ok(WindowPage {
            posts: vec![item(1),item(2),deleted], ..Default::default()
        }));
        let posts = &s.chat.peek.as_ref().unwrap().posts;
        assert_eq!(posts.iter().map(|p|p.message.as_str()).collect::<Vec<_>>(), ["1","edited","4"]);
        assert!(!s.running("view") && !s.running("sidebar-read"));
    }
    #[test]
    fn preview_cold_edits_require_membership_in_page_or_live_posts() {
        let mut s = Controller::new(egui::Context::default(), false);
        let id = "b".repeat(26);
        s.chat.channels.push(Channel { id: id.clone(), ..Default::default() });
        s.chat.members.insert(id.clone(), Membership { channel_id: id.clone(), ..Default::default() });
        let item = |n: i64, v: i64| Post {
            channel_id: id.clone(), id: format!("{n:026}"), create_at: n,
            update_at: v, message: v.to_string(), ..Default::default()
        };
        s.start_peek(id.clone());
        let peek = s.chat.peek.as_mut().unwrap();
        let token = peek.token;
        for post in [item(1, 21), item(1, 11), item(2, 12), item(3, 13)] {
            peek.receive(&post, false, true);
        }
        peek.receive(&item(4, 4), true, true);
        peek.receive(&item(4, 14), false, true);
        assert_eq!(peek.posts.len(), 1);
        s.finish_peek(token, id.clone(), Ok(WindowPage {
            posts: vec![item(1, 1), item(2, 22)], ..Default::default()
        }));
        let peek = s.chat.peek.as_ref().unwrap();
        assert_eq!(peek.posts.iter().map(|p| p.update_at).collect::<Vec<_>>(), [21, 22, 14]);
        assert!(peek.edits.is_empty() && peek.live.is_empty());
        assert!(!s.running("view") && !s.running("sidebar-read"));
    }
    #[test]
    fn split_late_pages_scope_and_revocation() {
        let mut s = Controller::new(egui::Context::default(), false);
        let id = "b".repeat(26);
        s.chat.channels.push(Channel {
            id: id.clone(),
            ..Default::default()
        });
        s.chat.members.insert(
            id.clone(),
            Membership {
                channel_id: id.clone(),
                ..Default::default()
            },
        );
        s.pin_side(id.clone());
        let stale = s.chat.split.token;
        s.unpin_side();
        s.pin_side(id.clone());
        let token = s.chat.split.token;
        let page = || WindowPage {
            posts: vec![
                Post {
                    channel_id: id.clone(),
                    id: "1".repeat(26),
                    ..Default::default()
                },
                Post {
                    channel_id: "foreign".into(),
                    id: "2".repeat(26),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        s.accept_side(stale, id.clone(), false, Ok(page()));
        assert!(!s.chat.extra.cache.contains_key(&id));
        s.accept_side(token, id.clone(), false, Ok(page()));
        s.accept_side(token, id.clone(), false, Ok(page()));
        assert_eq!(s.chat.extra.cache[&id].posts.len(), 1);
        s.accept_side(token, id.clone(), false, Err(Error::Network));
        assert!(s.chat.pinned(&id));
        s.start_peek(id.clone());
        assert_eq!(s.chat.peek.as_ref().unwrap().posts.len(), 1);
        s.accept_side(token, id.clone(), false, Err(Error::Forbidden));
        assert!(s.chat.peek.is_none());
        assert!(!s.chat.extra.cache.contains_key(&id) && !s.chat.valid_slot(&id));
    }
}
#[test]
fn split_preview_read_only_wire() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let mut s = Controller::new(egui::Context::default(), false);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    s.api = Some(
        Api::restore(
            &serde_json::from_value(
                serde_json::json!({"base":base,"user_id":"m".repeat(26),"token":"fixture"}),
            )
            .unwrap(),
        )
        .unwrap(),
    );
    let ch = "b".repeat(26);
    let post = "p".repeat(26);
    s.chat.channels.push(Channel {
        id: ch.clone(),
        kind: "O".into(),
        last_post_at: 22000,
        ..Default::default()
    });
    s.chat.members.insert(
        ch.clone(),
        Membership {
            channel_id: ch.clone(),
            last_viewed_at: 11000,
            ..Default::default()
        },
    );
    s.chat.current = "a".repeat(26);
    s.start_peek(ch.clone());
    let start = Instant::now();
    let mut gets = 0;
    while start.elapsed() < Duration::from_secs(5) {
        if let Ok((mut client, _)) = listener.accept() {
            client.set_nonblocking(false).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut buf = [0; 4096];
            let n = client.read(&mut buf).unwrap();
            let line = String::from_utf8_lossy(&buf[..n]);
            assert!(line.starts_with(&format!("GET /api/v4/channels/{ch}/posts?")));
            gets += 1;
            let response=serde_json::json!({"order":[post],"posts":{(post.clone()):{"id":post,"user_id":"u".repeat(26),"channel_id":ch,"create_at":22000,"message":"Preview"}}}).to_string();
            write!(client,"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{response}",response.len()).unwrap();
        }
        if let Ok((key, _, reply)) = s.rx.try_recv() {
            assert_eq!(key, "peek");
            s.apply(reply.unwrap());
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(gets, 1);
    let peek = s.chat.peek.as_ref().unwrap();
    assert_eq!(peek.posts.len(), 1);
    assert_eq!(s.chat.members[&ch].last_viewed_at, 11000);
    assert!(s.chat.pending_reads.is_empty() && !s.running("view") && !s.running("sidebar-read"));
    assert_eq!(s.chat.current, "a".repeat(26));
    let token = peek.token;
    s.close_peek();
    s.finish_peek(token, ch.clone(), Ok(WindowPage::default()));
    assert!(s.chat.peek.is_none() && !s.chat.extra.cache.contains_key(&ch));
}

impl Chat {
    pub fn needs_files(&self, p: &Post) -> bool {
        p.incomplete_files()
            && !self.removals.contains(&p.id)
            && !self
                .extra
                .meta_attempts
                .iter()
                .any(|(id, at)| id == &p.id && at.elapsed().as_secs() < 120)
    }
}
impl Controller {
    // Older websocket events sometimes carry file_ids without metadata.files.
    // Re-fetch a visible post at most once per retry interval. Never view a channel here.
    pub fn repair_files(&mut self, channel: String, id: String) {
        if self.paused || self.running("post-file-info") || !self.chat.side_candidate(&channel) {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let attempts = &mut self.chat.extra.meta_attempts;
        if attempts
            .iter()
            .any(|(k, t)| k == &id && t.elapsed().as_secs() < 120)
            || attempts
                .iter()
                .rev()
                .take_while(|(_, t)| t.elapsed().as_secs() < 60)
                .count()
                >= 20
        {
            return;
        }
        if attempts.len() >= 64 {
            attempts.pop_front();
        }
        attempts.push_back((id.clone(), Instant::now()));
        let session = self.chat.drag_nonce;
        self.run("post-file-info", async move {
            let result = api.get_post(&id).await;
            Ok(Reply::RepairFiles(
                session,
                channel,
                id,
                result.ok().map(Box::new),
            ))
        })
    }
    pub(super) fn finish_files(&mut self, session: u64, ch: &str, id: &str, post: &Post) {
        let c = &mut self.chat;
        if c.drag_nonce != session
            || !c.side_candidate(ch)
            || post.id != id
            || post.channel_id != ch
            || c.removals.contains(id)
            || post.delete_at != 0
            || post.files().is_empty()
            || post.props["is_sensitive"] == true
            || post.props["is_burn_on_read"] == true
            || post.kind.contains("burn_on_read")
        {
            return;
        }
        let apply = |posts: &mut [Post]| {
            let Some(p) = posts
                .iter_mut()
                .find(|p| p.id == id && p.channel_id == ch && p.incomplete_files())
            else {
                return false;
            };
            let Some(ids) = p.file_ids.as_ref() else {
                return false;
            };
            let mut files = Vec::new();
            for f in post.files() {
                if ids.contains(&f.id)
                    && (f.post_id.is_empty() || f.post_id == id)
                    && !files.iter().any(|v: &FileInfo| v.id == f.id)
                {
                    files.push(f.clone())
                }
            }
            if files.len() != ids.len() {
                return false;
            }
            p.metadata.get_or_insert_with(Default::default).files = Some(files);
            true
        };
        if c.current == ch && apply(&mut c.feed.posts) {
            c.feed.version += 1;
        }
        if let Some(t) = c.extra.cache.get_mut(ch)
            && apply(&mut t.posts)
        {
            t.version += 1;
        }
        if let Some(peek) = &mut c.peek
            && peek.id == ch
        {
            apply(&mut peek.posts);
        }
        apply(&mut c.results);
    }
}

#[test]
fn media26_partial_file_event() {
    let mut s = Controller::new(egui::Context::default(), false);
    let id = "p".repeat(26);
    let ch = "a".repeat(26);
    let f = "f".repeat(26);
    let c = &mut s.chat;
    c.channels.push(Channel {
        id: ch.clone(),
        kind: "O".into(),
        ..Default::default()
    });
    c.members.insert(
        ch.clone(),
        Membership {
            channel_id: ch.clone(),
            ..Default::default()
        },
    );
    c.current = ch.clone();
    let mut p = Post {
        id: id.clone(),
        channel_id: ch.clone(),
        file_ids: Some(vec![f.clone()]),
        message: "Original".into(),
        ..Default::default()
    };
    assert!(p.incomplete_files());
    c.feed.upsert(p.clone());
    c.results.push(p.clone());
    c.extra
        .cache
        .entry(ch.clone())
        .or_default()
        .upsert(p.clone());
    let session = c.drag_nonce;
    s.start_peek(ch.clone());
    p.message = "Stale response".into();
    p.metadata = Some(Metadata {
        files: Some(vec![FileInfo {
            id: f,
            name: "preview.PNG".into(),
            post_id: id.clone(),
            mime_type: "application/octet-stream".into(),
            ..Default::default()
        }]),
        ..Default::default()
    });
    s.finish_files(session.wrapping_add(1), &ch, &id, &p);
    s.finish_files(session, "another", &id, &p);
    p.props = serde_json::json!({"is_sensitive":true});
    s.finish_files(session, &ch, &id, &p);
    assert!(s.chat.feed.posts[0].incomplete_files());
    p.props = serde_json::Value::Null;
    s.finish_files(session, &ch, &id, &p);
    let c = &s.chat;
    for v in [
        &c.feed.posts[0],
        &c.results[0],
        &c.extra.cache[&ch].posts[0],
        &c.peek.as_ref().unwrap().posts[0],
    ] {
        assert!(!v.incomplete_files() && v.files()[0].picture());
        assert_eq!(v.message, "Original");
    }
}
