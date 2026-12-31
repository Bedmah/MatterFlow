use crate::model::Post;
use std::collections::{HashMap, VecDeque};
pub const LIMIT: usize = 1200;
// A timeline can be evicted and rebuilt with exactly the same per-post version.
// A cached row index is meaningful only within one such generation.
struct Generation(u64);
impl Default for Generation {
    fn default() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}
#[derive(Default)]
pub struct Timeline {
    generation: Generation,
    // Only IDs created while the tail request was outstanding survive a
    // complete snapshot that no longer contains them.
    refreshing: Option<std::collections::HashSet<String>>,
    pending_edits: HashMap<String, Post>,
    // A paged snapshot can trail live traffic already received before the
    // request. Track only actual arrivals, never rows from a cached page.
    live_tail: std::collections::HashSet<String>,
    /// The first unresolved gap must survive moving this page between chat panes.
    pub missing_tail: i64,
    /// Exclusive history edge travels with the cached posts. None means no older page.
    pub before: Option<String>,
    /// A bounded secondary lane can also have a newer page.
    pub newer: Option<String>,
    pub posts: Vec<Post>,
    pub version: u64,
    // Restored deletion positions and individual live events do not describe
    // a history window. Only a page response (even an empty one) does.
    received_page: bool,
    removed: VecDeque<String>,
    // Only the position remains. Deleted text and attachments never enter the render list.
    markers: VecDeque<(String, i64, String)>,
}
impl Timeline {
    pub fn generation(&self) -> u64 { self.generation.0 }
    pub fn refreshing(&self) -> bool {
        self.refreshing.is_some()
    }
    pub fn begin_refresh(&mut self) {
        self.refreshing = Some(Default::default());
        self.pending_edits.clear();
    }

    /// An edit arriving before the original post is only applicable if the
    /// in-flight page confirms that the post is part of this history window.
    pub fn note_edit(&mut self, p: &Post) {
        if self.refreshing.is_some()
            && (self.pending_edits.len() < crate::api::PAGE || self.pending_edits.contains_key(&p.id))
            && self.pending_edits.get(&p.id).is_none_or(|old| old.update_at <= p.update_at)
        {
            self.pending_edits.insert(p.id.clone(), p.clone());
        }
    }

    /// A replica can lag events which arrived immediately *before* a GET.
    /// Keep that live suffix through one contradictory response while the
    /// caller schedules a bounded follow-up. Never rescue mere cached rows.
    pub fn hold_live_tail(&mut self, page: &[Post]) -> Option<i64> {
        let arrivals = self.refreshing.as_mut()?;
        let edge = page.last().map_or(0, |p| p.create_at);
        let mut held = None;
        for post in self.posts.iter().rev().take_while(|p| p.create_at >= edge) {
            if self.live_tail.contains(&post.id)
                && (post.create_at > edge || !page.iter().any(|row| row.id == post.id))
                && arrivals.insert(post.id.clone())
            {
                held.get_or_insert(post.create_at);
            }
        }
        held
    }

    /// The server owns the returned range. Absence is not a deletion event:
    /// evict omitted cache rows, but never invent tombstones or discard events
    /// that arrived while this snapshot was in flight.
    pub fn prepare_recent(&mut self, page: &[Post], before: Option<String>) {
        self.newer = None;
        let arrivals = self.refreshing.take();
        if page.is_empty() && before.is_some() {
            // A filtered page still has an older cursor, not a complete history.
            self.before = before;
            return;
        }
        let partial = before.is_some();
        let first = page.first();
        let preserve_prefix = before.is_some() && first.is_some_and(|p| {
            self.posts.first().is_some_and(|old| (old.create_at, &old.id) < (p.create_at, &p.id))
                && self.posts.iter().any(|old| old.id == p.id)
        });
        if !preserve_prefix {
            self.before = before;
        }
        if self.posts.is_empty() {
            return;
        }
        let returned: std::collections::HashSet<_> = page.iter().map(|p| p.id.as_str()).collect();
        let previous = self.posts.len();
        self.posts.retain(|p| {
            returned.contains(p.id.as_str())
                || arrivals.as_ref().is_some_and(|ids| ids.contains(&p.id))
                || ((partial || self.missing_tail > 0) && self.live_tail.contains(&p.id)
                    && page.last().is_some_and(|last| p.create_at >= last.create_at))
                || (!self.received_page && page.last().is_none_or(|last| p.create_at >= last.create_at))
                || (preserve_prefix && first.is_some_and(|f| (p.create_at, &p.id) < (f.create_at, &f.id)))
        });
        if !self.live_tail.is_empty() {
            self.live_tail = self.posts.iter().filter(|p| {
                self.live_tail.contains(&p.id) && !returned.contains(p.id.as_str())
            }).map(|p| p.id.clone()).collect();
        }
        if self.posts.len() != previous {
            self.generation = Generation::default();
            self.version = self.version.wrapping_add(1);
        }
    }

    pub fn has_page(&self) -> bool {
        self.received_page
    }

    pub fn markers<'a>(
        &'a self,
        root: Option<&'a str>,
        inline: bool,
    ) -> impl Iterator<Item = i64> + Clone + 'a {
        let root = root.unwrap_or("");
        self.markers
            .iter()
            .filter_map(move |(_, at, owner)| (inline || owner == root).then_some(*at))
    }
    pub fn deleted_reply(&mut self,p:&Post){self.mark(&p.id,p.create_at,&p.root_id)}
    pub fn mark(&mut self,id:&str,at:i64,root:&str){
        self.delete(id.into());
        if at>0&&!self.markers.iter().any(|(key,..)|key==id){
            self.markers.push_back((id.to_owned(),at,root.to_owned()));self.version+=1;
        }
    }
    pub fn positions<'a>(&'a self,root:Option<&'a str>,inline:bool)->impl Iterator<Item=(i64,&'a str)>+'a{
        let root=root.unwrap_or("");
        self.markers.iter().filter_map(move |(id,at,r)|(inline||r==root).then_some((*at,id.as_str())))
    }
    pub fn delete(&mut self, id: String) {
        self.pending_edits.remove(&id);
        self.live_tail.remove(&id);
        if let Some(ids) = &mut self.refreshing {
            ids.remove(&id);
        }
        if self.removed.contains(&id) {
            return;
        }
        if let Some(i) = self.posts.iter().position(|p| p.id == id) {
            let removed = self.posts.remove(i);
            self.markers
                .push_back((removed.id, removed.create_at, removed.root_id));
        }
        self.removed.push_back(id);
        if self.removed.len() > LIMIT
            && let Some(old) = self.removed.pop_front()
        {
            self.markers.retain(|(key, ..)| *key != old);
        }
        self.version += 1;
    }
    pub fn upsert(&mut self, post: Post) {
        self.insert(post, true);
    }
    fn insert(&mut self, post: Post, live: bool) {
        if post.delete_at != 0 {
            self.deleted_reply(&post);
            return;
        }
        if self.removed.contains(&post.id) {
            return;
        }
        if let Some(old) = self.posts.iter_mut().find(|p| p.id == post.id) {
            if old.update_at > post.update_at {
                return;
            }
            *old = post;
        } else {
            let i = self
                .posts
                .partition_point(|p| (p.create_at, &p.id) < (post.create_at, &post.id));
            if live {
                self.live_tail.insert(post.id.clone());
                if let Some(ids) = &mut self.refreshing {
                    ids.insert(post.id.clone());
                }
            }
            self.posts.insert(i, post);
            if self.posts.len() > LIMIT {
                let dropped = self.posts.remove(0);
                self.live_tail.remove(&dropped.id);
                if let Some(ids) = &mut self.refreshing {
                    ids.remove(&dropped.id);
                }
                self.before = self.posts.first().map(|p| p.id.clone());
            }
        }
        self.version += 1
    }
    pub fn page(&mut self, posts: Vec<Post>) {
        self.merge_window(posts, false);
    }
    /// Merge before trimming. Replayed pages may overlap after reconnect.
    /// Return true only if a distinct record fell off the opposite edge.
    pub fn merge_window(&mut self, mut posts: Vec<Post>, older: bool) -> bool {
        if !self.pending_edits.is_empty() {
            for p in &mut posts {
                if p.delete_at == 0 && let Some(edit) = self.pending_edits.remove(&p.id)
                    && edit.update_at >= p.update_at && edit.channel_id == p.channel_id
                {
                    *p = edit;
                }
            }
            self.pending_edits.clear();
        }
        self.received_page = true;
        if posts.is_empty() {
            return false;
        }
        if posts.len() < 24 && posts.len() + self.posts.len() <= LIMIT {
            for p in posts {
                self.insert(p, false);
            }
            return false;
        }
        let mut removed = std::collections::HashSet::new();
        for p in posts.iter().filter(|p| p.delete_at != 0) {
            if removed.insert(p.id.clone()) {
                self.deleted_reply(p);
            }
        }
        let mut positions: HashMap<_, _> = self
            .posts
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.clone(), i))
            .collect();
        let initial = self.posts.len();
        for p in posts {
            if removed.contains(&p.id) || self.removed.contains(&p.id) {
                continue;
            }
            if let Some(&i) = positions.get(&p.id) {
                if self.posts[i].update_at > p.update_at {
                    continue;
                }
                self.posts[i] = p;
            } else {
                positions.insert(p.id.clone(), self.posts.len());
                self.posts.push(p);
            }
            self.version += 1;
        }
        if self.posts.len() > initial {
            self.posts
                .sort_unstable_by(|a, b| (a.create_at, &a.id).cmp(&(b.create_at, &b.id)));
        }
        let extra = self.posts.len().saturating_sub(LIMIT);
        if older {
            self.posts.truncate(LIMIT);
        } else if extra > 0 {
            self.posts.drain(..extra);
            self.before = self.posts.first().map(|p| p.id.clone());
        }
        if extra > 0 && !self.live_tail.is_empty() {
            let kept: std::collections::HashSet<_> = self.posts.iter().map(|p| p.id.as_str()).collect();
            self.live_tail.retain(|id| kept.contains(id.as_str()));
            if let Some(arrivals) = &mut self.refreshing {
                arrivals.retain(|id| kept.contains(id.as_str()));
            }
        }
        extra > 0
    }
}
#[derive(Default, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Drafts(
    HashMap<String, String>,
    pub HashMap<String, String>,
    /// Attachments still to be reselected after restart, by channel/thread.
    pub HashMap<String, usize>,
);
impl Drafts {
    pub fn entries(&self) -> impl Iterator<Item = (&String, &String)> {
        self.0.iter().filter(|(_, t)| !t.is_empty())
    }
    pub fn get(&self, ch: &str) -> &str {
        self.0.get(ch).map_or("", String::as_str)
    }
    pub fn text(&mut self, ch: &str) -> &mut String {
        self.0.entry(ch.to_owned()).or_default()
    }
    pub fn move_matching(&mut self, dest: &mut Self, select: impl Fn(&str) -> bool) {
        dest.0.extend(self.0.extract_if(|key, _| select(key)).filter(|(_,text)| !text.is_empty()));
        dest.1.extend(self.1.extract_if(|key, _| select(key)));
        dest.2.extend(self.2.extract_if(|key, _| select(key)));
    }
    pub fn clear_threads(&mut self, prefix: &str) {
        self.0.retain(|k, _| !k.starts_with(prefix));
        self.1.retain(|k, _| !k.starts_with(prefix));
        self.2.retain(|k, _| !k.starts_with(prefix));
    }
    pub fn clear(&mut self, ch: &str) {
        self.0.remove(ch);
        self.1.remove(ch);
        self.2.remove(ch);
    }
    pub fn file_added(&mut self, ch: &str) {
        if let Some(n) = self.2.get_mut(ch) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.2.remove(ch);
            }
        }
    }
    pub fn has(&self, ch: &str) -> bool {
        self.2.contains_key(ch) || self.1.contains_key(ch) || self.0.get(ch).is_some_and(|s| !s.is_empty())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn item(n: i64, update: i64) -> Post {
        Post {
            id: n.to_string(),
            create_at: n,
            update_at: update,
            ..Default::default()
        }
    }
    #[test]
    fn disjoint_refresh_keeps_cursor_and_live_tail() {
        let mut t = Timeline::default();
        t.page((1..=60).map(|i| item(i, i)).collect());
        let generation = t.generation();
        t.begin_refresh();
        t.upsert(item(181, 181));
        let next: Vec<_> = (121..=180).map(|i| item(i,i)).collect();
        t.prepare_recent(&next, Some(next[0].id.clone()));
        t.page(next);
        assert_ne!(generation, t.generation());
        assert_eq!(t.before.as_ref(), Some(&t.posts[0].id));
        assert_eq!(t.posts.len(), 61);
        assert_eq!(t.posts.last().unwrap().create_at, 181);
        t.merge_window((61..=120).map(|i| item(i,i)).collect(), true);
        assert_eq!(t.posts.len(), 121);
        assert!(t.posts.windows(2).all(|p| p[0].create_at + 1 == p[1].create_at));
    }

    #[test]
    fn empty_snapshot_does_not_remove_racing_arrival() {
        let mut t = Timeline::default();
        t.page(vec![item(1,1)]);
        t.begin_refresh();
        t.upsert(item(2,2));
        t.prepare_recent(&[], None);
        assert_eq!(t.posts.last().unwrap().create_at, 2);
        t.begin_refresh();
        t.prepare_recent(&[], None);
        assert!(t.posts.is_empty());
    }
    #[test]
    fn refresh_replaces_only_the_snapshot_range() {
        let mut t = Timeline::default();
        t.page((1..=4).map(|i| item(i, i)).collect());
        t.begin_refresh();
        t.upsert(item(6, 6));
        let page = vec![item(1,1), item(3,3), item(4,4), item(5,5)];
        t.prepare_recent(&page, None);
        t.page(page);
        assert_eq!(t.posts.iter().map(|p| p.create_at).collect::<Vec<_>>(), [1,3,4,5,6]);
        assert_eq!(t.markers(None, true).count(), 0);
        t.begin_refresh();
        t.upsert(item(7, 7));
        t.prepare_recent(&[], None);
        assert_eq!(t.posts.iter().map(|p| p.create_at).collect::<Vec<_>>(), [7]);
    }

    #[test]
    fn short_page_keeps_live_tail_and_full_edit_queue_accepts_newer_versions() {
        let mut t = Timeline::default();
        t.page(vec![item(1,1)]);
        t.upsert(item(5,5));
        t.begin_refresh();
        t.upsert(item(6,6));
        for n in 2..2 + crate::api::PAGE as i64 {
            t.note_edit(&item(n, 100));
        }
        t.note_edit(&item(2, 200));
        t.note_edit(&item(2, 150));
        let page = vec![item(2,2),item(3,3),item(4,4)];
        t.prepare_recent(&page, Some("2".into()));
        t.page(page);
        assert_eq!(t.posts.iter().map(|p| p.create_at).collect::<Vec<_>>(), [2,3,4,5,6]);
        assert_eq!(t.posts[0].update_at, 200);
        assert_eq!(t.before.as_deref(), Some("2"));
        assert!(t.pending_edits.is_empty());
    }
    #[test]
    fn repeated_deletion_cannot_evict_other_tombstones() {
        let mut t = Timeline::default();
        t.delete("1".into());
        for _ in 0..=LIMIT {
            t.delete("2".into());
        }
        t.page(vec![item(1, 1)]);
        assert!(t.posts.is_empty());
    }
    #[test]
    fn seeded_replay() {
        let mut seed = 0x5EED_u32;
        let mut t = Timeline::default();
        let mut oracle = std::collections::BTreeMap::new();
        let mut deleted = std::collections::HashSet::new();
        for step in 1..=6000 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let id = i64::from(seed >> 16) % 300;
            if seed.is_multiple_of(41) {
                t.delete(id.to_string());
                deleted.insert(id);
                oracle.remove(&id);
            } else {
                let v = if seed.is_multiple_of(3) {
                    step / 2
                } else {
                    step
                };
                t.page(vec![item(id, v), item(id, v)]);
                if !deleted.contains(&id) {
                    let old = oracle.entry(id).or_insert(0i64);
                    *old = (*old).max(v);
                }
            }
            assert!(
                t.posts
                    .iter()
                    .map(|p| (p.create_at, p.update_at))
                    .eq(oracle.iter().map(|(&k, &v)| (k, v))),
                "step {step}"
            );
        }
    }
    #[test]
    fn no_resurrection() {
        let mut t = Timeline::default();
        t.upsert(item(2, 8));
        t.page(vec![item(1, 1), item(2, 2)]);
        assert_eq!(t.posts.len(), 2);
        assert_eq!(t.posts[1].update_at, 8);
        t.delete("2".into());
        t.upsert(item(2, 9));
        assert_eq!(t.posts.len(), 1)
    }
    #[test]
    fn drafts_per_channel() {
        let mut d = Drafts::default();
        d.text("a").push_str("Привет");
        assert!(!d.has("b"));
        assert_eq!(d.text("a"), "Привет");
        d.clear("a");
        assert!(!d.has("a"))
    }
    #[test]
    fn page_boundaries_and_direction() {
        for n in [0, 1, 23, 24, 25, LIMIT - 1, LIMIT, LIMIT + 1] {
            for older in [true, false] {
                let mut t = Timeline::default();
                let more = t.merge_window((0..n as i64).map(|id| item(id, 1)).collect(), older);
                assert_eq!(more, n > LIMIT);
                let start = if older { 0 } else { n.saturating_sub(LIMIT) };
                assert!(
                    t.posts
                        .iter()
                        .map(|p| p.create_at)
                        .eq((start..start + n.min(LIMIT)).map(|k| k as i64))
                );
                if n > 1 {
                    let mut gone = item(1, 2);
                    gone.delete_at = 2;
                    let mut page = vec![item(1, 1); 24];
                    page.push(gone);
                    page.push(item(1, 3));
                    assert!(!t.merge_window(page, older));
                    assert!(t.posts.iter().all(|p| p.id != "1"));
                }
            }
        }
    }
    #[test]
    fn bounded_stream() {
        let start = std::time::Instant::now();
        let mut t = Timeline::default();
        for i in 0..50_000 {
            t.upsert(item(i, i));
        }
        assert_eq!(t.posts.len(), LIMIT);
        assert_eq!(t.posts.last().unwrap().create_at, 49999);
        println!("50k stream: {:?}", start.elapsed())
    }
}
