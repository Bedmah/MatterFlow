//! Redaction positions, scoped to the signed-in account. No message bodies or attachments.
use serde::Deserialize;
use std::collections::{HashMap, HashSet, VecDeque};
const MAX: usize = 4096;
#[derive(Clone, Deserialize, serde::Serialize, Default, Debug)]
#[serde(default)]
pub struct Position {
    pub id: String,
    pub channel_id: String,
    pub root_id: String,
    pub create_at: i64,
    #[serde(rename = "user_id")]
    pub author: String,
    #[serde(skip)]
    pub actor: String,
    pub delete_at: i64,
}
impl Position {
    pub fn from_post(p: &crate::model::Post) -> Self {
        Self {
            id: p.id.clone(),
            channel_id: p.channel_id.clone(),
            root_id: p.root_id.clone(),
            create_at: p.create_at,
            author: p.user_id.clone(),
            actor: String::new(),
            delete_at: p.delete_at,
        }
    }
}
#[derive(Default)]
pub struct Journal {
    rows: VecDeque<Position>,
    clocks: HashMap<String, i64>,

    latest: HashMap<String, (i64, i64)>,

    ids: HashSet<String>,

    checked: HashSet<String>,
    backoff: HashMap<String, std::time::Instant>,
    dirty: Option<std::time::Instant>,
}
impl Journal {
    pub fn find(&self, id: &str) -> Option<&Position> {
        if !self.ids.contains(id){return None}
        self.rows.iter().rev().find(|r| r.id == id)
    }
    pub fn contains(&self, id: &str) -> bool {
        self.ids.contains(id)
    }
    pub fn for_channel<'a>(&'a self, ch: &'a str) -> impl Iterator<Item = &'a Position> {
        self.rows.iter().filter(move |p| p.channel_id == ch)
    }
    pub fn tail(&self, ch: &str, all: bool) -> Option<i64> {
        self.latest
            .get(ch)
            .map(|p| if all { p.0 } else { p.1 })
            .filter(|at| *at > 0)
    }
    fn index(latest: &mut HashMap<String, (i64, i64)>, pos: &Position) {
        let e = latest.entry(pos.channel_id.clone()).or_default();
        e.0 = e.0.max(pos.create_at);
        if pos.root_id.is_empty() {
            e.1 = e.1.max(pos.create_at)
        }
    }
    pub fn record(&mut self, mut pos: Position) {
        if pos.id.is_empty()
            || pos.channel_id.is_empty()
            || pos.id.len() > 128
            || pos.root_id.len() > 128
            || pos.channel_id.len() > 128
        {
            return;
        }
        if pos.author.len() > 128 {
            pos.author.clear()
        }
        if pos.actor.len() > 128 {
            pos.actor.clear()
        }
        self.dirty.get_or_insert_with(std::time::Instant::now);
        Self::index(&mut self.latest, &pos);
        if !self.ids.insert(pos.id.clone()) {
            if let Some(old) = self
                .rows
                .iter_mut()
                .find(|r| r.id == pos.id && r.channel_id == pos.channel_id)
            {
                if old.create_at <= 0 {
                    old.create_at = pos.create_at;
                    old.root_id = pos.root_id;
                }
                if old.author.is_empty() && !pos.author.is_empty() {
                    old.author = pos.author;
                }
                if old.actor.is_empty() && !pos.actor.is_empty() {
                    old.actor = pos.actor;
                }
                if old.delete_at == 0 && pos.delete_at > 0 {
                    old.delete_at = pos.delete_at;
                }
            }
            return;
        }
        self.rows.push_back(pos);

        if self.rows.len() > MAX
            && let Some(old) = self.rows.pop_front()
        {
            self.ids.remove(&old.id);
            self.latest.remove(&old.channel_id);
            for row in self.rows.iter().filter(|r| r.channel_id == old.channel_id) {
                Self::index(&mut self.latest, row)
            }
        }
    }
    pub fn observe(&mut self, ch: &str, at: i64) {
        if at <= 0 || ch.is_empty() || at <= *self.clocks.get(ch).unwrap_or(&0) {
            return;
        }
        if self.clocks.len() >= 256
            && !self.clocks.contains_key(ch)
            && let Some(key) = self
                .clocks
                .iter()
                .min_by_key(|(_, t)| *t)
                .map(|(k, _)| k.clone())
        {
            self.clocks.remove(&key);
        }
        self.clocks.insert(ch.to_owned(), at);
        self.dirty.get_or_insert_with(std::time::Instant::now);
    }
    pub fn reconnect(&mut self) {
        self.checked.clear();
        self.backoff.clear();
    }
    pub fn since(&mut self, ch: &str) -> Option<i64> {
        if self.checked.contains(ch)
            || self
                .backoff
                .get(ch)
                .is_some_and(|t| std::time::Instant::now() < *t)
        {
            return None;
        }
        if !self.checked.insert(ch.to_owned()) {
            return None;
        }
        self.clocks.get(ch).map(|v| (*v - 1).max(1))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deletion_metadata_is_not_a_message_or_a_claim_about_the_actor() {
        let p:Position=serde_json::from_str(r#"{"id":"a","user_id":"sender","message":"secret","actor":"fake","props":{"delete_by":"fake"}}"#).unwrap();
        assert_eq!(p.author, "sender");
        assert!(p.actor.is_empty());
        assert!(!format!("{p:?}").contains("secret"));
    }
    #[test]
    fn removed_session_only_preserves_position() {
        let mut j = Journal::default();
        let mut p = crate::model::Post {
            id: "p".into(),
            channel_id: "room".into(),
            message: "sensitive".into(),
            create_at: 135,
            ..Default::default()
        };
        j.observe("room", 143);
        for _ in 0..2 {
            j.record(Position::from_post(&p));
            p.create_at = 190;
        }
        let mut restored = j;
        assert!(restored.contains("p"));
        assert_eq!(restored.rows.len(), 1);
        assert_eq!(restored.rows[0].create_at, 135);
        assert_eq!(restored.since("room"), Some(142));
        assert_eq!(restored.since("room"), None);
        restored.reconnect();
        assert_eq!(restored.since("room"), Some(142));
    }
}

fn valid(s: &str) -> bool {
    s.len() == 26 && s.bytes().all(|c| c.is_ascii_alphanumeric())
}
fn persistable(p: &Position) -> bool {
    valid(&p.id)
        && valid(&p.channel_id)
        && p.create_at > 0
        && (p.root_id.is_empty() || valid(&p.root_id))
}
impl Journal {
    pub fn forget(&mut self, ch: &str) {
        self.rows.retain(|p| p.channel_id != ch);
        self.ids = self.rows.iter().map(|p| p.id.clone()).collect();
        self.clocks.remove(ch);
        self.latest.remove(ch);
        self.checked.remove(ch);
        self.dirty = Some(std::time::Instant::now());
    }
    fn save_to(&self, path: &std::path::Path, scope: &str) -> Option<()> {
        if scope.is_empty() {
            return None;
        }
        let mut rows: Vec<_> = self
            .rows
            .iter()
            .filter(|p| persistable(p))
            .cloned()
            .collect();
        for p in &mut rows {
            if !valid(&p.author) {
                p.author.clear()
            }
        }
        let times: HashMap<_, _> = self.clocks.iter().filter(|(ch, _)| valid(ch)).collect();
        let data = serde_json::to_vec(&(rows, times)).ok()?;
        let buf =
            crate::drafts::protect(&data, format!("MF/positions/v1/{scope}").as_bytes(), true)?;
        std::fs::create_dir_all(path.parent()?).ok()?;
        let tmp = path.with_extension(format!("{:016x}.tmp", rand::random::<u64>()));
        use std::io::Write;
        let mut file = std::fs::File::create_new(&tmp).ok()?;
        let wrote = file.write_all(&buf);
        drop(file);
        if wrote.and_then(|_| std::fs::rename(&tmp, path)).is_err() {
            let _ = std::fs::remove_file(tmp);
            return None;
        }
        Some(())
    }
    fn read_from(path: &std::path::Path, scope: &str) -> Option<Self> {
        if scope.is_empty() || path.metadata().ok()?.len() > 2_097_152 {
            return None;
        }
        let buf = crate::drafts::protect(
            &std::fs::read(path).ok()?,
            format!("MF/positions/v1/{scope}").as_bytes(),
            false,
        )?;
        let (rows, times): (Vec<Position>, HashMap<String, i64>) =
            serde_json::from_slice(&buf).ok()?;
        let mut j = Self::default();
        for p in rows.into_iter().filter(persistable) {
            j.record(p)
        }
        for (ch, at) in times {
            if valid(&ch) {
                j.observe(&ch, at)
            }
        }
        j.dirty = None;
        Some(j)
    }
    pub fn restore(slot: u8, account: &str) -> Self {
        crate::updates::local()
            .ok()
            .and_then(|d| {
                Self::read_from(
                    &d.join(format!("removed-{slot}.dat")),
                    &format!("{slot}/{account}"),
                )
            })
            .unwrap_or_default()
    }
    pub fn flush(&mut self, slot: u8, account: &str, force: bool) -> Option<std::time::Duration> {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let due = self.dirty? + Duration::from_secs(2);
        if !force && now < due {
            return Some(due - now);
        }
        let saved = crate::updates::local()
            .ok()
            .filter(|_| !account.is_empty())
            .and_then(|d| {
                self.save_to(
                    &d.join(format!("removed-{slot}.dat")),
                    &format!("{slot}/{account}"),
                )
            });
        if saved.is_some() {
            self.dirty = None;
            None
        } else {
            self.dirty = Some(now + Duration::from_secs(28));
            Some(Duration::from_secs(30))
        }
    }
    pub fn retry(&mut self, ch: &str, edge: i64) {
        self.checked.remove(ch);
        self.backoff.insert(
            ch.to_owned(),
            std::time::Instant::now() + std::time::Duration::from_secs(60),
        );
        self.clocks.insert(ch.to_owned(), edge.saturating_add(1));
    }
}
#[test]
fn deleted_metadata_restart_keeps_only_positions() {
    let mut j = Journal::default();
    let mut p = crate::model::Post {
        id: "p".repeat(26),
        user_id: "u".repeat(26),
        channel_id: "a".repeat(26),
        message: "secret".into(),
        create_at: 78,
        delete_at: 88,
        ..Default::default()
    };
    j.record(Position::from_post(&p));
    p.id = "q".repeat(26);
    p.root_id = "r".repeat(26);
    p.create_at = 93;
    j.record(Position::from_post(&p));
    let dir = std::env::temp_dir().join(format!("marker-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let f = dir.join("pos.dat");
    j.save_to(&f, "one").unwrap();
    assert!(Journal::read_from(&f, "two").is_none());
    let mut read = Journal::read_from(&f, "one").unwrap();
    assert_eq!(read.tail(&p.channel_id, false), Some(78));
    assert_eq!(read.tail(&p.channel_id, true), Some(93));
    assert_eq!(read.find(&p.id).unwrap().author, p.user_id);
    read.forget(&p.channel_id);
    assert!(!read.contains(&p.id));
    std::fs::remove_file(f).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
