use crate::model::Post;
use std::collections::{HashMap, VecDeque};
pub const LIMIT: usize = 1200;
#[derive(Default)]
pub struct Timeline {
    pub posts: Vec<Post>,
    pub version: u64,
    removed: VecDeque<String>,
}
impl Timeline {
    pub fn delete(&mut self, id: String) {
        self.posts.retain(|p| p.id != id);
        self.removed.push_back(id);
        if self.removed.len() > LIMIT {
            self.removed.pop_front();
        }
        self.version += 1;
    }
    pub fn upsert(&mut self, post: Post) {
        if post.delete_at != 0 {
            self.delete(post.id);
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
            }
        }
        self.version += 1
    }
    pub fn page(&mut self, posts: Vec<Post>) {
        for p in posts {
            self.upsert(p)
        }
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
