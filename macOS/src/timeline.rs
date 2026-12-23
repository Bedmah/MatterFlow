use crate::model::Post;
use std::collections::{HashMap, VecDeque};
pub const LIMIT: usize = 1200;
#[derive(Default)]
pub struct Timeline {
    /// Exclusive history edge travels with the cached posts. None means no older page.
    pub before: Option<String>,
    pub posts: Vec<Post>,
    pub version: u64,
    removed: VecDeque<String>,
    // Only the position remains. Deleted text and attachments never enter the render list.
    markers: VecDeque<(String, i64, String)>,
}
impl Timeline {
    pub fn markers<'a>(
        &'a self,
        root: Option<&'a str>,
        inline: bool,
    ) -> impl Iterator<Item = i64> + 'a {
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
            self.posts.insert(i, post);
            if self.posts.len() > LIMIT {
                self.posts.remove(0);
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
    pub fn merge_window(&mut self, posts: Vec<Post>, older: bool) -> bool {
        if posts.is_empty() {
            return false;
        }
        if posts.len() < 24 && posts.len() + self.posts.len() <= LIMIT {
            for p in posts {
                self.upsert(p);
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
        extra > 0
    }
}
#[derive(Default)]
pub struct Drafts(HashMap<String, String>, pub HashMap<String, String>);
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
    pub fn clear_threads(&mut self, prefix: &str) {
        self.0.retain(|k, _| !k.starts_with(prefix));
        self.1.retain(|k, _| !k.starts_with(prefix));
    }
    pub fn clear(&mut self, ch: &str) {
        self.0.remove(ch);
        self.1.remove(ch);
    }
    pub fn has(&self, ch: &str) -> bool {
        self.1.contains_key(ch) || self.0.get(ch).is_some_and(|s| !s.is_empty())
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
