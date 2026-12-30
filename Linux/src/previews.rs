//! Short in-memory previews, loaded on demand for visible rows. The activity timestamp
//! may refer to a collapsed reply, so it is only a refresh key, not a filter.
use super::*;
type Key = (bool, i64);
const BATCH_SIZE: usize = 3;
pub(super) struct Entry(String, Key, Result<Option<Post>>);
#[derive(Default)]
pub(super) struct Store {
    pub(super) held: HashMap<String, Post>,
    recheck: HashSet<String>,
    sampled: HashMap<String, Key>,
    // Keep a compact clock after eviction. Avoid reloading the same
    // offscreen channels indefinitely when a team exceeds the text cache.
    evicted: HashMap<String, (i64, Key)>,
    visible: HashSet<String>,
    empty: HashSet<String>,
    dead: std::collections::VecDeque<String>,
    retry: HashMap<String, Instant>,
    next: Option<Instant>,
    skipped: HashMap<String, i64>,
}
impl Store {
    fn observe_rows(&mut self, visible: &[String], now: Instant) {
        // Avoid spending three requests per frame group on rows merely
        // passing through the viewport. Never shorten an active backoff.
        let entering = visible.iter().any(|id| !self.visible.contains(id));
        if entering && !self.visible.is_empty() {
            self.next = self.next.max(Some(now + Duration::from_millis(120)));
        }
        if entering || self.visible.len() != visible.len() {
            self.visible.clear();
            self.visible.extend(visible.iter().cloned());
        }
    }
    pub(super) fn forget(&mut self, ch: &str) {
        self.held.remove(ch);
        self.skipped.remove(ch);
        self.recheck.remove(ch);
        self.sampled.remove(ch);
        self.evicted.remove(ch);
        self.visible.remove(ch);
        self.retry.remove(ch);
        self.empty.remove(ch);
    }
    pub(super) fn deleted(&mut self, ch: &str, id: &str) {
        self.forget(ch);
        self.recheck.insert(ch.to_owned());
        if self.dead.iter().any(|old| old == id) {
            return;
        }
        if self.dead.len() >= 512 {
            self.dead.pop_front();
        }
        self.dead.push_back(id.into());
    }
}
fn key(c: &Chat, ch: &Channel) -> Key {
    let crt = !c.peer_dialog(ch);
    (
        crt,
        if crt && ch.last_root_post_at > 0 {
            ch.last_root_post_at
        } else {
            ch.last_post_at
        },
    )
}
fn order(p: &Post) -> (i64, &str, i64, bool) {
    (
        p.create_at,
        &p.id,
        p.update_at.max(p.edit_at),
        !p.files().is_empty(),
    )
}
impl Chat {
    // The row clock, preview and sort key describe the same conversation event.
    // last_post_at includes replies even when the channel timeline does not.
    pub fn row_time(&self, ch: &Channel) -> i64 {
        if let Some(&(stamp, _)) = self.preview.evicted.get(&ch.id) {
            return self
                .preview_post(ch)
                .map_or(stamp, |p| stamp.max(p.create_at));
        }
        if let Some(p) = self.preview_post(ch) {
            return p.create_at;
        }
        if self.preview.recheck.contains(&ch.id) || self.preview_empty(ch) {
            return 0;
        }
        // Cold bootstrap only. Never let a raw channel clock override a post.
        let clock = if self.peer_dialog(ch) {
            ch.last_post_at
        } else {
            ch.last_root_post_at
        };
        if self
            .preview
            .skipped
            .get(&ch.id)
            .is_some_and(|t| *t >= clock)
        {
            0
        } else {
            clock
        }
    }
    pub fn preview_post(&self, ch: &Channel) -> Option<&Post> {
        let feed = if self.current == ch.id && !self.extra.context {
            Some(&self.feed)
        } else {
            self.extra.cache.get(&ch.id)
        };
        let crt = !self.peer_dialog(ch);
        let valid = |p: &&Post| p.sidebar_post(crt);
        let cached = feed.and_then(|t| t.posts.iter().rev().find(valid));
        cached
            .into_iter()
            .chain(self.extra.snippets.get(&ch.id).filter(valid))
            .max_by(|a, b| order(a).cmp(&order(b)))
    }
    pub fn preview_empty(&self, ch: &Channel) -> bool {
        self.preview.empty.contains(&ch.id)
            && self.preview.sampled.get(&ch.id) == Some(&key(self, ch))
    }
}
impl Controller {
    pub(super) fn recover_previews(&mut self) {
        for (id, post) in std::mem::take(&mut self.chat.preview.held) {
            if self.chat.members.contains_key(&id) && !self.chat.extra.snippets.contains_key(&id) {
                self.remember_preview(&post);
                self.chat.preview.recheck.insert(id);
            }
        }
    }
    pub(super) fn remember_preview(&mut self, p: &Post) {
        let c = &mut self.chat;
        let Some(ch) = c.channels.iter().find(|x| x.id == p.channel_id) else {
            return;
        };
        if p.system_notice() {
            c.preview
                .skipped
                .entry(ch.id.clone())
                .and_modify(|v| *v = (*v).max(p.create_at))
                .or_insert(p.create_at);
            return;
        }
        if !p.sidebar_post(!c.peer_dialog(ch)) || c.removals.contains(&p.id) || c.preview.dead.contains(&p.id) {
            return;
        }
        if c.preview
            .evicted
            .get(&ch.id)
            .is_some_and(|(stamp, _)| *stamp > p.create_at)
        {
            return;
        }
        c.preview.evicted.remove(&ch.id);
        let items = &mut c.extra.snippets;
        if items.get(&ch.id).is_some_and(|last| order(last) > order(p)) {
            return;
        }
        if items.len() >= 2048
            && !items.contains_key(&ch.id)
            && let Some(id) = items
                .iter()
                .min_by_key(|(id, p)| (c.preview.visible.contains(*id), p.create_at))
                .map(|(k, _)| k.clone())
            && let Some(old) = items.remove(&id)
            && let Some(ch) = c.channels.iter().find(|x| x.id == id)
        {
            let k = key(c, ch);
            c.preview.evicted.insert(id, (old.create_at, k));
        }
        let items = &mut c.extra.snippets;
        let files = p
            .files()
            .iter()
            .take(10)
            .map(|v| FileInfo {
                name: v.name.chars().take(128).collect(),
                mime_type: v.mime_type.clone(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let missing = files.is_empty() && p.file_ids.as_ref().is_some_and(|v| !v.is_empty());
        let sensitive = p.props["is_sensitive"] == true
            || p.props["is_burn_on_read"] == true
            || p.kind.contains("burn_on_read");
        let mut post = Post {
            id: p.id.clone(),
            channel_id: ch.id.clone(),
            user_id: p.user_id.clone(),
            kind: p.kind.clone(),
            create_at: p.create_at,
            update_at: p.update_at,
            edit_at: p.edit_at,
            root_id: p.root_id.clone(),
            ..Default::default()
        };
        if sensitive {
            post.props = serde_json::json!({"is_sensitive":true})
        } else {
            post.message = p.message.chars().take(512).collect();
            // The desktop quote fallback is only identifiable with its target.
            if let Some(id) = p.props["mattermost_qt_reply_to_post_id"]
                .as_str()
                .filter(|v| quote::valid(v))
            {
                post.props = serde_json::json!({"mattermost_qt_reply_to_post_id":id});
            }
            if !files.is_empty() {
                post.metadata = Some(Metadata {
                    files: Some(files),
                    ..Default::default()
                });
            }
            if missing {
                post.file_ids = Some(vec![String::new()]);
            }
        }
        c.preview.empty.remove(&ch.id);
        if missing {
            c.preview.sampled.remove(&ch.id);
        }
        items.insert(ch.id.clone(), post);
    }
    pub fn fetch_previews(&mut self, visible: &[String]) {
        if self.paused || !self.chat.online {
            return;
        }
        let now = Instant::now();
        self.chat.preview.observe_rows(visible, now);
        if self.running("previews") {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        if let Some(wait) = self
            .chat
            .preview
            .next
            .and_then(|v| v.checked_duration_since(now))
        {
            self.ctx.request_repaint_after(wait);
            return;
        }
        let c = &self.chat;
        let mut batch = Vec::new();
        let wanted = |ch: &Channel| {
            if c.current == ch.id && c.loading
                || c.preview.retry.get(&ch.id).is_some_and(|v| *v > now)
            {
                return None;
            }
            let k = key(c, ch);
            if let Some((_, prev)) = c.preview.evicted.get(&ch.id) {
                if prev == &k && !c.preview.visible.contains(&ch.id) {
                    return None;
                }
            } else if c.preview.sampled.get(&ch.id) == Some(&k)
                || !c.preview.recheck.contains(&ch.id)
                    && c.preview_post(ch).is_some_and(|p| {
                        p.create_at >= k.1
                            && !(p.files().is_empty()
                                && p.file_ids.as_ref().is_some_and(|x| !x.is_empty()))
                    })
            {
                return None;
            }
            Some((ch.id.clone(), k))
        };
        for id in visible {
            if let Some(item) = c.channels.iter().find(|ch| &ch.id == id).and_then(wanted) {
                batch.push(item)
            }
            if batch.len() == BATCH_SIZE {
                break;
            }
        }
        // A server can expose thousands of rooms. Scrolling makes them eligible
        // without polling the history of rooms the user has never seen.
        let delay = Duration::from_millis(if batch.is_empty(){ 750 }else{ 450 });
        self.chat.preview.next = Some(now + delay);
        self.ctx.request_repaint_after(delay);
        if batch.is_empty() {
            return;
        }

        self.run("previews", async move {
            // Keep the existing request budget and a single cancellable job.
            // Independent, visible rows need not wait for each other's RTT.
            let rows = futures_util::future::join_all(batch.into_iter().map(|(ch, k)| {
                let api = &api;
                async move {
                    let result = api.latest_visible(&ch, k.0).await;
                    Entry(ch, k, result)
                }
            })).await;
            Ok(Reply::Previews(rows))
        });
    }
    pub(super) fn receive_previews(&mut self, batch: Vec<Entry>) {
        let mut profiles = false;
        for Entry(id, k, res) in batch {
            if !self
                .chat
                .channels
                .iter()
                .any(|ch| ch.id == id && key(&self.chat, ch) == k)
            {
                continue;
            }
            let rechecking = res.is_ok() && self.chat.preview.recheck.remove(&id);
            match res {
                Ok(Some(p)) => {
                    self.chat.preview.evicted.remove(&id);
                    if rechecking
                        && self
                            .chat
                            .extra
                            .snippets
                            .get(&id)
                            .is_some_and(|v| v.create_at > p.create_at && v.create_at <= k.1)
                    {
                        self.chat.extra.snippets.remove(&id);
                    }
                    if self.chat.removals.contains(&p.id)||self.chat.preview.dead.contains(&p.id) {
                        self.chat
                            .preview
                            .retry
                            .insert(id, Instant::now() + Duration::from_secs(2));
                        continue;
                    }
                    self.chat.track_signal(&p);
 self.remember_preview(&p);
                    profiles |= !self.chat.users.contains_key(&p.user_id);
                    self.chat.preview.sampled.insert(id, k);
                }
                Ok(None) => {
                    self.chat.preview.evicted.remove(&id);
                    if self
                        .chat
                        .extra
                        .snippets
                        .get(&id)
                        .is_none_or(|p| p.create_at <= k.1)
                    {
                        self.chat.extra.snippets.remove(&id);
                        self.chat.extra.cache.remove(&id);
                        self.chat.preview.empty.insert(id.clone());
                    }
                    self.chat.preview.sampled.insert(id, k);
                }
                Err(Error::Forbidden | Error::Missing) => {
                    self.chat.extra.cache.remove(&id);
                    self.chat.extra.snippets.remove(&id);
                    self.chat.preview.forget(&id);
                    self.chat.preview.sampled.insert(id, k);
                    self.list_at
                        .get_or_insert(Instant::now() + Duration::from_secs(1));
                }
                Err(e @ (Error::Expired | Error::Terms)) => {
                    self.logout(Some(e));
                    return;
                }
                Err(e) => {
                    let wait = Duration::from_secs(if let Error::Rate(s) = e {
                        s.clamp(15, 3600)
                    } else {
                        30
                    });
                    self.chat.preview.retry.insert(id, Instant::now() + wait);
                    if matches!(e, Error::Rate(_) | Error::Network | Error::Timeout) {
                        // Parallel replies can carry different Retry-After values.
                        let next = &mut self.chat.preview.next;
                        *next = (*next).max(Some(Instant::now() + wait));
                    }
                    self.ctx.request_repaint_after(wait);
                }
            }
        }
        if profiles {
            self.profiles()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_defers_new_rows_without_extending_a_stationary_wait() {
        let mut store = Store::default();
        let now = Instant::now();
        store.observe_rows(&["first".into()], now);
        assert!(store.next.is_none());
        store.observe_rows(&["middle".into()], now);
        let due = store.next.unwrap();
        assert!(due > now);
        store.observe_rows(&["middle".into()], due);
        assert_eq!(store.next, Some(due));
        store.next = Some(now + Duration::from_secs(30));
        store.observe_rows(&["last".into()], due);
        assert_eq!(store.next, Some(now + Duration::from_secs(30)));
    }

    #[test]
    fn concurrent_preview_failures_keep_longest_backoff_and_valid_results() {
        let mut s = Controller::new(egui::Context::default(), false);
        for id in ["slow", "ok", "timeout"] {
            s.chat.channels.push(Channel {
                id: id.into(),
                kind: "O".into(),
                last_root_post_at: 20,
                ..Default::default()
            });
        }
        let k = key(&s.chat, &s.chat.channels[0]);
        let start = Instant::now();
        s.receive_previews(vec![
            Entry("slow".into(), k, Err(Error::Rate(120))),
            Entry("ok".into(), k, Ok(None)),
            Entry("timeout".into(), k, Err(Error::Timeout)),
        ]);
        assert!(s.chat.preview.next.unwrap() >= start + Duration::from_secs(120));
        assert!(s.chat.preview.empty.contains("ok"));
        assert_eq!(s.chat.preview.retry.len(), 2);
    }
}
