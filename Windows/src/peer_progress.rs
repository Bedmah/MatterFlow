//! Read-only evidence for a single authorized one-to-one Mattermost dialog.
//! The calling controller owns the lifetime of the visit, permissions and retry policy.
use serde::Deserialize;
use std::{collections::HashMap, sync::Arc};

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Evidence {
    Sent,
    ChatMarked,
    ChatViewed,
    Acknowledged,
}

impl Evidence {
    pub fn tooltip(self, ru: bool) -> &'static str {
        match (self == Self::Sent, ru) {
            (true, true) => "Отправлено",
            (true, false) => "Sent",
            (false, true) => "Прочитано",
            (false, false) => "Read",
        }
    }
    pub fn source(self, ru: bool) -> &'static str {
        match (self, ru) {
            (Self::Sent, true) => "Отправлено",
            (Self::ChatMarked, true) => "У собеседника чат отмечен прочитанным",
            (Self::ChatViewed, true) => "Отметка просмотра чата дошла до сообщения",
            (Self::Acknowledged, true) => "Собеседник подтвердил это сообщение",
            (Self::Sent, false) => "Sent",
            (Self::ChatMarked, false) => "Chat marked as read by recipient",
            (Self::ChatViewed, false) => "Recipient's chat view covers this message",
            (Self::Acknowledged, false) => "Recipient acknowledged this message",
        }
    }
}

/// Map from a server post, never from a pending or failed send.
#[derive(Clone, Copy)]
pub struct Message<'a> {
    pub id: &'a str,
    pub channel_id: &'a str,
    pub user_id: &'a str,
    pub root_id: &'a str,
    pub kind: &'a str,
    pub create_at: i64,
    pub delete_at: i64,
    pub accepted: bool,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Ack {
    pub user_id: String,
    pub post_id: String,
    pub channel_id: String,
    pub acknowledged_at: i64,
}

// Missing counters differ from explicit zeroes. Do not deserialize into the
// application's own unread model with #[serde(default)] integers.
#[derive(Deserialize)]
pub struct Snapshot {
    id: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    last_post_at: i64,
    last_root_post_at: Option<i64>,
    total_msg_count_root: Option<i64>,
    total_msg_count: Option<i64>,
}

#[derive(Deserialize)]
pub struct Membership {
    user_id: String,
    channel_id: String,
    last_viewed_at: Option<i64>,
    msg_count_root: Option<i64>,
    msg_count: Option<i64>,
}

struct Dialog {
    server: String,
    me: String,
    channel: String,
    peer: String,
}

fn valid_id(id: &str) -> bool {
    id.len() == 26
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

fn other<'a>(name: &'a str, me: &str) -> Option<&'a str> {
    let (a, b) = name.split_once("__")?;
    let peer = if a == me {
        b
    } else if b == me {
        a
    } else {
        return None;
    };
    (peer != me && valid_id(peer)).then_some(peer)
}

pub struct Tracker {
    dialog: Arc<Dialog>,
    latest: Option<Arc<()>>,
    known: HashMap<String, (i64, Evidence)>,
}

/// One logical request per channel. IDs are frozen before the first GET.
pub struct Probe {
    dialog: Arc<Dialog>,
    token: Arc<()>,
    cohort: Vec<(String, i64)>,
}

pub struct ResultSet {
    token: Arc<()>,
    pub fields_available: bool,
    covered: Vec<(String, i64, Evidence)>,
}

impl Tracker {
    pub fn same_peer(&self, id: &str) -> bool {
        self.dialog.peer == id
    }
    pub fn ack(&self, post: &Message<'_>, acks: &[Ack]) -> bool {
        !acks.is_empty() && self.evidence(post, acks) == Some(Evidence::Acknowledged)
    }

    /// 'server' must be the normalized base including any configured subpath.
    /// Create one per (account session, channel). Call leave on navigation.
    /// Drop the entire session cache on logout or when replacing its identity.
    pub fn new(server: &str, me: &str, channel: &str, kind: &str, name: &str) -> Option<Self> {
        if server.is_empty() || kind != "D" || !valid_id(me) || !valid_id(channel) {
            return None;
        }
        let peer = other(name, me)?;
        Some(Self {
            dialog: Arc::new(Dialog {
                server: server.into(),
                me: me.into(),
                channel: channel.into(),
                peer: peer.into(),
            }),
            latest: None,
            known: HashMap::new(),
        })
    }

    fn eligible(&self, post: &Message<'_>) -> bool {
        post.accepted
            && valid_id(post.id)
            && post.channel_id == self.dialog.channel
            && post.user_id == self.dialog.me
            && post.create_at > 0
            && post.delete_at == 0
            && post.kind.is_empty()
    }

    /// None means this provider must not paint a mark. Use the existing UI.
    /// Acknowledgements come from current server metadata and can be withdrawn.
    pub fn evidence(&self, post: &Message<'_>, acks: &[Ack]) -> Option<Evidence> {
        if !self.eligible(post) {
            return None;
        }
        if acks.iter().any(|a| {
            a.user_id == self.dialog.peer
                && a.post_id == post.id
                && a.channel_id == self.dialog.channel
                && a.acknowledged_at >= post.create_at
        }) {
            return Some(Evidence::Acknowledged);
        }
        if !post.root_id.is_empty() {
            return Some(Evidence::Sent);
        }
        Some(
            self.known
                .get(post.id)
                .filter(|(at, _)| *at == post.create_at)
                .map_or(Evidence::Sent, |(_, e)| *e),
        )
    }

    /// Pass the loaded outgoing messages still awaiting peer evidence.
    /// A later request invalidates an earlier reply. Caller coalesces overlapping triggers.
    pub fn begin<'a>(&mut self, posts: impl IntoIterator<Item = Message<'a>>) -> Option<Probe> {
        let cohort: Vec<_> = posts
            .into_iter()
            .filter(|p| p.root_id.is_empty() && self.evidence(p, &[]) == Some(Evidence::Sent))
            .map(|p| (p.id.to_owned(), p.create_at))
            .collect();
        if cohort.is_empty() {
            return None;
        }
        let token = Arc::new(());
        self.latest = Some(token.clone());
        Some(Probe {
            dialog: self.dialog.clone(),
            token,
            cohort,
        })
    }

    /// An obsolete, foreign, or duplicate batch cannot mutate this visit.
    pub fn apply(&mut self, result: ResultSet) -> bool {
        if !self
            .latest
            .as_ref()
            .is_some_and(|t| Arc::ptr_eq(t, &result.token))
        {
            return false;
        }
        self.latest = None;
        let mut changed = false;
        for (id, at, level) in result.covered {
            let item = self.known.entry(id).or_insert((at, Evidence::Sent));
            if item.0 == at && item.1 < level {
                item.1 = level;
                changed = true;
            }
        }
        changed
    }

    /// Cancel an outstanding visit while retaining known message IDs for this
    /// signed-in dialog. Never share the tracker with a different login.
    pub fn leave(&mut self) {
        self.latest = None;
    }

    /// Use on a permission or policy change. Network timeouts do not call this.
    pub fn clear(&mut self) {
        self.latest = None;
        self.known.clear();
    }

    /// Optional eviction along with the timeline's trimmed pages.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.known.retain(|id, _| keep(id));
    }
}

impl Probe {
    pub fn channel_id(&self) -> &str {
        &self.dialog.channel
    }
    pub fn peer_id(&self) -> &str {
        &self.dialog.peer
    }
    pub fn server(&self) -> &str {
        &self.dialog.server
    }
    pub fn account_id(&self) -> &str {
        &self.dialog.me
    }

    pub fn matches(&self, chat: &Snapshot) -> bool {
        chat.kind == "D"
            && chat.id == self.dialog.channel
            && other(&chat.name, &self.dialog.me) == Some(self.peer_id())
    }

    /// Correlate only data returned to this account through its authorized API.
    /// No time is inferred from counts, and a count never confirms a specific text.
    pub fn resolve(self, chat: Snapshot, member: Membership) -> Option<ResultSet> {
        if !self.matches(&chat)
            || member.user_id != self.dialog.peer
            || member.channel_id != self.dialog.channel
        {
            return None;
        }
        let through = match chat.last_root_post_at {
            Some(t) if t > 0 && t <= chat.last_post_at => t,
            None if chat.last_post_at > 0 => chat.last_post_at,
            _ => return None,
        };
        let caught_up = match (chat.total_msg_count_root, member.msg_count_root) {
            (Some(total), Some(read)) => total > 0 && total == read,
            (None, None) => matches!((chat.total_msg_count,member.msg_count),
                (Some(total),Some(read)) if total > 0 && total == read),
            _ => false,
        };
        let viewed = member
            .last_viewed_at
            .filter(|v| *v > 0 && *v <= chat.last_post_at);
        let covered = self
            .cohort
            .into_iter()
            .filter_map(|(id, at)| {
                if at > through {
                    return None;
                }
                let level = if viewed.is_some_and(|v| at <= v) {
                    Evidence::ChatViewed
                } else if caught_up {
                    Evidence::ChatMarked
                } else {
                    return None;
                };
                Some((id, at, level))
            })
            .collect();
        Some(ResultSet {
            token: self.token,
            fields_available: viewed.is_some()
                || matches!((chat.total_msg_count_root,member.msg_count_root),(Some(t),Some(m)) if t>0 && m>=0 && m<=t)
                || matches!((chat.total_msg_count_root,member.msg_count_root,chat.total_msg_count,member.msg_count),(None,None,Some(t),Some(m)) if t>0 && m>=0 && m<=t),
            covered,
        })
    }
}

// Only authenticated snapshots of individual root IDs survive page eviction.
// An unread suffix is never subtracted from the post count to guess a boundary.
#[derive(Clone, Default, serde::Serialize, Deserialize)]
pub struct Journal(HashMap<String, (String, String, i64, bool)>);
impl Journal {
    fn path(slot: u8) -> Option<std::path::PathBuf> {
        Some(
            crate::updates::local()
                .ok()?
                .join(format!("progress-{slot}.dat")),
        )
    }
    pub fn clear(slot: u8) {
        if let Some(f) = Self::path(slot) {
            let _ = std::fs::remove_file(f);
        }
    }
    pub fn remove(&mut self, channel: &str) {
        self.0.retain(|_, r| r.0 != channel);
    }
    pub fn load(slot: u8, scope: &str) -> Option<Self> {
        let file = Self::path(slot)?;
        if scope.is_empty() || file.metadata().ok()?.len() > 1024 * 1024 {
            return None;
        }
        let buf = crate::drafts::protect(
            &std::fs::read(file).ok()?,
            format!("MatterFlow/progress/v1/{slot}/{scope}").as_bytes(),
            false,
        )?;
        let journal: Self = serde_json::from_slice(&buf).ok()?;
        (journal.0.len() <= 4096).then_some(journal)
    }
    pub fn save(&self, slot: u8, scope: &str) -> Option<()> {
        if scope.is_empty() {
            return None;
        }
        let file = Self::path(slot)?;
        let data = crate::drafts::protect(
            &serde_json::to_vec(self).ok()?,
            format!("MatterFlow/progress/v1/{slot}/{scope}").as_bytes(),
            true,
        )?;
        std::fs::create_dir_all(file.parent()?).ok()?;
        let temp = file.with_extension(format!("{:032x}.tmp", rand::random::<u128>()));
        if std::fs::write(&temp, &data)
            .and_then(|_| std::fs::rename(&temp, file))
            .is_err()
        {
            let _ = std::fs::remove_file(temp);
            return None;
        }
        Some(())
    }
    pub fn refresh(
        &mut self,
        tracker: &mut Tracker,
        posts: impl Iterator<Item = (String, i64)>,
    ) -> bool {
        let d = &tracker.dialog;
        let mut dirty = false;
        for (id, at) in posts {
            if let Some((ch, peer, t, view)) = self.0.get(&id)
                && *ch == d.channel
                && *peer == d.peer
                && *t == at
            {
                tracker.known.entry(id.clone()).or_insert((
                    at,
                    if *view {
                        Evidence::ChatViewed
                    } else {
                        Evidence::ChatMarked
                    },
                ));
            }
            if let Some((t, e @ (Evidence::ChatViewed | Evidence::ChatMarked))) =
                tracker.known.get(&id)
                && *t == at
            {
                let value = (
                    d.channel.clone(),
                    d.peer.clone(),
                    at,
                    *e == Evidence::ChatViewed,
                );
                if self.0.get(&id) != Some(&value) {
                    self.0.insert(id, value);
                    dirty = true
                }
            }
        }
        if self.0.len() > 4096 {
            let mut rows: Vec<_> = self.0.iter().map(|(k, r)| (r.2, k.clone())).collect();
            rows.sort_unstable();
            for (_, key) in rows.iter().take(rows.len() - 4096) {
                self.0.remove(key);
            }
        }
        dirty
    }
}

#[test]
fn short_tips_keep_provider_details_separate() {
    for e in [
        Evidence::Sent,
        Evidence::ChatMarked,
        Evidence::ChatViewed,
        Evidence::Acknowledged,
    ] {
        assert_eq!(
            e.tooltip(true),
            if e == Evidence::Sent {
                "Отправлено"
            } else {
                "Прочитано"
            }
        );
        assert_eq!(
            e.tooltip(false),
            if e == Evidence::Sent { "Sent" } else { "Read" }
        );
        if e != Evidence::Sent {
            assert_ne!(e.tooltip(true), e.source(true))
        }
    }
}
#[cfg(test)]
mod history_tests {
    use super::*;
    #[test]
    fn old_root_restore_does_not_cover_newer_or_other_participant() {
        let me = "a".repeat(26);
        let peer = "b".repeat(26);
        let ch = "c".repeat(26);
        let old = "d".repeat(26);
        let new = "e".repeat(26);
        let mut log = Journal::default();
        let name = format!("{me}__{peer}");
        let build =
            |name: &str| Tracker::new("https://example.invalid", &me, &ch, "D", name).unwrap();
        let mut tracker = build(&name);
        let p = Message {
            id: &old,
            channel_id: &ch,
            user_id: &me,
            root_id: "",
            kind: "",
            create_at: 100,
            delete_at: 0,
            accepted: true,
        };
        let q = Message {
            id: &new,
            create_at: 300,
            ..p
        };
        let probe = tracker.begin([Message { ..p }, Message { ..q }]).unwrap();
        let chat = Snapshot {
            id: ch.clone(),
            kind: "D".into(),
            name: name.clone(),
            last_root_post_at: Some(300),
            last_post_at: 300,
            total_msg_count_root: Some(12),
            total_msg_count: None,
        };
        let member = Membership {
            user_id: peer.clone(),
            channel_id: ch.clone(),
            last_viewed_at: Some(200),
            msg_count_root: Some(11),
            msg_count: None,
        };
        assert!(tracker.apply(probe.resolve(chat, member).unwrap()));
        let rows = [(old.clone(), 100), (new.clone(), 300)];
        assert!(log.refresh(&mut tracker, rows.clone().into_iter()));
        let mut log: Journal = serde_json::from_slice(&serde_json::to_vec(&log).unwrap()).unwrap();
        let mut restore = build(&name);
        log.refresh(&mut restore, rows.clone().into_iter());
        assert_eq!(restore.evidence(&p, &[]), Some(Evidence::ChatViewed));
        assert_eq!(restore.evidence(&q, &[]), Some(Evidence::Sent));
        let mut other = build(&format!("{me}__{}", "f".repeat(26)));
        log.refresh(&mut other, rows.clone().into_iter());
        assert_eq!(other.evidence(&p, &[]), Some(Evidence::Sent));
        log.remove(&ch);
        let mut revoked = build(&name);
        log.refresh(&mut revoked, rows.into_iter());
        assert_eq!(revoked.evidence(&p, &[]), Some(Evidence::Sent));
    }
}
