//! Client-side notification policy. No changes to server-side read state.

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Chat {
        let mut c = Chat::default();
        c.me.id = "self".into();
        c.me.username = "demo".into();
        c.channels.push(Channel {
            id: "one".into(),
            kind: "D".into(),
            total_msg_count: 3,
            ..Default::default()
        });
        c.members.insert(
            "one".into(),
            Membership {
                mention_count: 3,
                ..Default::default()
            },
        );
        c
    }
    fn post(id: &str, text: &str) -> Post {
        Post {
            id: id.into(),
            user_id: "peer".into(),
            channel_id: "one".into(),
            message: text.into(),
            create_at: 10,
            ..Default::default()
        }
    }
    #[test]
    fn shell23_matches_inbox(){
        let mut c=sample();
        c.track_signal(&post("p","@demo"));
        let excluded=HashSet::from(["one".to_owned()]);
        assert_eq!(c.shell_totals(Some(&excluded),true),[0;6]);
        assert_eq!(c.shell_totals(None,true),[1,3,1,1,1,0]);
        c.signals.shell_all=true;
        assert_eq!(c.shell_totals(Some(&excluded),true),[1,3,1,1,1,0]);
        let m=c.members.get_mut("one").unwrap();m.mention_count=0;m.msg_count=3;m.last_viewed_at=11;
        assert_eq!(c.shell_totals(None,true),[0;6]);
    }
    #[test]
    fn direct_is_not_an_at() {
        let mut c = sample();
        for text in [
            "привет",
            "@demo2",
            "user@demo",
            "https://example.invalid/@demo",
            "[@demo](https://example.invalid)",
            "> @demo",
            "\x60@demo\x60",
            "~~~\n@demo\n~~~",
        ] {
            c.track_signal(&post("p", text));
            assert_eq!(c.signals_for(&c.channels[0]).at, 0, "{text}");
        }
        let p = post("p", "**@DeMo**");
        c.track_signal(&p);
        c.track_signal(&p);
        let v = c.signals_for(&c.channels[0]);
        assert_eq!((v.regular, v.at, v.dm), (2, 1, true));
        assert_eq!(c.mention_target(&c.channels[0]).as_deref(), Some("p"));
        assert_eq!(c.tray_total(), 1);
        c.signals.tray = 1;
        assert_eq!(c.tray_total(), 3);
        c.evidence.forget("p");
        assert_eq!(c.signals_for(&c.channels[0]).at, 0);
        c.track_signal(&p);
        c.members.get_mut("one").unwrap().last_viewed_at = 10;
        assert_eq!(c.signals_for(&c.channels[0]).at, 0);
    }
    #[test]
    fn mute_and_exceptions() {
        let mut c = sample();
        c.track_signal(&post("p", "@demo"));
        c.members.get_mut("one").unwrap().notify_props =
            serde_json::json!({"mark_unread":"mention"});
        let v = c.signals_for(&c.channels[0]).visible(&c.signals);
        assert_eq!((v.at, v.regular), (1, 0));
        c.signals.muted_at = false;
        let v = c.signals_for(&c.channels[0]);
        assert_eq!((v.at, v.regular), (0, 3));
        assert_eq!(c.tray_total(), 0);
        c.signals.muted = true;
        assert_eq!(c.tray_total(), 1);
        let mute = Override {
            until: 2000,
            mode: 2,
            ..Default::default()
        };
        c.signals.set("user1", "ch", mute.clone());
        assert_eq!(c.signals.get("user2", "ch"), Override::default());
        assert_eq!(c.signals.delivery(PERSONAL, true, &mute, false, 1999), 0);
        assert_eq!(c.signals.delivery(PERSONAL, true, &mute, false, 2000), 2);
        assert_eq!(c.signals.delivery(DM, false, &mute, false, 2001), 0);
    }
    #[test]
    fn quiet_midnight_and_delivery() {
        let mut cfg = Config {
            schedule: true,
            days: [false; 7],
            ..Default::default()
        };
        cfg.days[6] = true;
        assert!(!cfg.scheduled(6, 5));
        assert!(cfg.scheduled(6, 1320));
        assert!(cfg.scheduled(0, 479));
        assert!(!cfg.scheduled(0, 480));
        let v = Override::default();
        assert_eq!(cfg.delivery(DM, false, &v, true, 0), 0);
        assert_eq!(cfg.delivery(CHANNEL, false, &v, false, 0), 0);
        cfg.exceptions = 1;
        assert_eq!(cfg.delivery(THREAD_AT, true, &v, true, 0), 2);
        assert_eq!(cfg.delivery(DM, false, &v, true, 0), 0);
        cfg.exceptions = 2;
        assert_eq!(cfg.delivery(DM, false, &v, true, 0), 2);
    }
    #[test]
    fn split_topics_are_not_double_counted() {
        let mut c = sample();
        c.extra.crt = true;
        c.channels[0].kind = "O".into();
        c.members.get_mut("one").unwrap().mention_count = 0;
        let mut p = post("tag", "@demo");
        p.root_id = "root".into();
        c.track_signal(&p);
        let t = Thread {
            id: "root".into(),
            last_viewed_at: 0,
            last_reply_at: 10,
            participants: None,
            post: Some(post("root", "Topic")),
            unread_mentions: 1,
            unread_replies: 3,
            reply_count: 6,
        };
        c.extra.tracked.push(t.clone());
        c.extra.older_unread.push(t);
        assert_eq!(c.topic_count(), 1);
        assert_eq!(c.tray_total(), 1);
        assert_eq!(c.total_for(1), 3);
        assert_eq!(c.total_for(3), 1);
        let v = c.thread_totals()["one"];
        assert_eq!((v.regular, v.at), (2, 1));
        let member = c.members.remove("one").unwrap();
        assert_eq!(c.shell_totals(None, true), [0; 6]);
        c.members.insert("one".into(), member);
        c.extra.tracked[0].post.as_mut().unwrap().delete_at = 55;
        assert_eq!(c.topic_count(), 0);
        assert_eq!(c.shell_totals(None, true), [0; 6]);
        c.extra.tracked[0].post.as_mut().unwrap().delete_at = 0;
        c.signals.messages = true;
        assert_eq!(c.tray_total(), 1);
        c.signals.thread_at = false;
        assert_eq!(c.total_for(3), 0);
        c.signals.set(
            "",
            "one",
            Override {
                skip_counts: true,
                ..Default::default()
            },
        );
        assert_eq!(c.tray_total(), 0);
    }
    #[test]
    fn opt_in_kinds() {
        let mut c = sample();
        c.channels[0].kind = "G".into();
        c.navigator.member.insert("design".into());
        c.me.notify_props = serde_json::json!({"mention_keys":"project"});
        for (id, text) in [
            ("1", "@design"),
            ("2", "@all"),
            ("3", "project"),
            ("4", "@other"),
        ] {
            c.track_signal(&post(id, text));
        }
        assert_eq!(c.signals_for(&c.channels[0]).at, 1);
        c.signals.wide_at = true;
        c.signals.keywords_at = true;
        assert_eq!(c.signals_for(&c.channels[0]).at, 3);
        c.signals.group_at = false;
        assert_eq!(c.signals_for(&c.channels[0]).at, 2);
    }
}

use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const DM: usize = 0;
pub const GROUP: usize = 1;
pub const PERSONAL: usize = 2;
pub const TEAM: usize = 3;
pub const THREAD_AT: usize = 4;
pub const CHANNEL: usize = 5;
pub const WIDE: usize = 6;
pub const FOLLOW: usize = 7;
pub const JIRA: usize = 8;
pub const SYSTEM: usize = 9;
pub const REACTION: usize = 10;
pub const KEYWORD: usize = 11;
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Override {
    pub mode: u8,
    pub until: i64,
    pub hide_badge: bool,
    pub skip_counts: bool,
    pub bypass: bool,
}
impl Override {
    pub fn paused(&self, now: i64) -> bool {
        self.until > now
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub rules: [u8; 12], // 0 silent, 1 alert, 2 alert with sound
    pub style: u8,
    pub messages: bool,
    pub tray: u8,
    pub taskbar: u8,
    pub shell_all:bool,
    pub shell_web:bool,
    pub muted: bool,
    pub muted_at: bool,
    pub all: bool,
    pub thread_new: bool,
    pub direct_red: bool,
    pub gray: bool,
    pub badges: bool,
    pub split: bool,
    pub group_at: bool,
    pub wide_at: bool,
    pub keywords_at: bool,
    pub dm_at: bool,
    pub thread_at: bool,
    pub portraits: bool,
    pub active: bool,
    pub burst: bool,
    pub meeting: bool,
    pub schedule: bool,
    pub days: [bool; 7],
    pub start: u16,
    pub end: u16,
    pub exceptions: u8,
    pub chats: HashMap<String, HashMap<String, Override>>,
    pub quiet_threads: HashMap<String, HashSet<String>>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            rules: [2, 2, 2, 2, 2, 0, 1, 1, 1, 0, 0, 2],
            style: 0,
            messages: false,
            tray: 0,
            taskbar:0,
            shell_all:false,
            shell_web:false,
            muted: false,
            muted_at: true,
            all: false,
            thread_new: true,
            direct_red: true,
            gray: true,
            badges: true,
            split: true,
            group_at: true,
            wide_at: false,
            keywords_at: false,
            dm_at: false,
            thread_at: true,
            portraits: true,
            active: false,
            burst: true,
            meeting: true,
            schedule: false,
            days: [true; 7],
            start: 1320,
            end: 480,
            exceptions: 0,
            chats: Default::default(),
            quiet_threads: Default::default(),
        }
    }
}
impl Config {
    pub fn thread_quiet(&self, scope: &str, root: &str) -> bool {
        !root.is_empty() && self.quiet_threads.get(scope).is_some_and(|s| s.contains(root))
    }
    pub fn toggle_thread(&mut self, scope: &str, root: &str) {
        if scope.is_empty() || root.is_empty() { return; }
        let set = self.quiet_threads.entry(scope.into()).or_default();
        if !set.remove(root) { set.insert(root.into()); }
        if set.is_empty() { self.quiet_threads.remove(scope); }
    }
    pub fn get(&self, scope: &str, ch: &str) -> Override {
        self.chats
            .get(scope)
            .and_then(|v| v.get(ch))
            .cloned()
            .unwrap_or_default()
    }
    pub fn set(&mut self, scope: &str, ch: &str, v: Override) {
        if v == Override::default() {
            if let Some(m) = self.chats.get_mut(scope) {
                m.remove(ch);
                if m.is_empty() {
                    self.chats.remove(scope);
                }
            }
        } else {
            self.chats
                .entry(scope.into())
                .or_default()
                .insert(ch.into(), v);
        }
    }
    pub fn scheduled(&self, day: usize, t: u16) -> bool {
        if !self.schedule {
            return false;
        }
        if self.start < self.end {
            self.days[day] && t >= self.start && t < self.end
        } else {
            self.days[day] && t >= self.start || self.days[(day + 6) % 7] && t < self.end
        }
    }
    pub fn quiet_now(&self) -> bool {
        if !self.schedule {
            return false;
        }
        let z = jiff::Zoned::now();
        self.scheduled(
            z.weekday().to_monday_zero_offset() as usize,
            z.hour() as u16 * 60 + z.minute() as u16,
        )
    }
    pub fn delivery(&self, ev: usize, at: bool, local: &Override, quiet: bool, now: i64) -> u8 {
        if local.paused(now) || local.mode == 3 || (local.mode == 2 && !at) {
            return 0;
        }
        if quiet
            && !local.bypass
            && !(self.exceptions > 0 && at || self.exceptions == 2 && ev == DM)
        {
            return 0;
        }
        let rule = self.rules[ev];
        if local.mode == 1 || local.mode == 2 {
            rule.max(1)
        } else {
            rule
        }
    }
    pub fn accepts(&self, kind: usize) -> bool {
        match kind {
            PERSONAL => true,
            TEAM => self.group_at,
            WIDE => self.wide_at,
            KEYWORD => self.keywords_at,
            _ => false,
        }
    }
}
pub fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub regular: i64,
    pub at: i64,
    pub muted: bool,
    pub dm: bool,
}
impl Counts {
    pub fn total(self) -> i64 {
        self.regular.saturating_add(self.at)
    }
    pub fn visible(mut self, cfg: &Config) -> Self {
        if self.muted && !cfg.muted {
            self.regular = 0
        }
        self
    }
    pub fn combine(&mut self, r: Self) {
        self.at = self.at.saturating_add(r.at);
        self.regular = self.regular.saturating_add(r.regular);
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub red: i64,
    pub blue: i64,
    pub total: i64,
    pub tags: i64,
}
impl Tally {
    pub fn add(&mut self, v: Counts, cfg: &Config) {
        self.record(v, cfg, cfg.messages)
    }
    fn record(&mut self, v: Counts, cfg: &Config, messages: bool) {
        let count = |n: i64| if messages { n } else { i64::from(n > 0) };
        let direct = v.dm && cfg.direct_red;
        self.total = self.total.saturating_add(count(v.total()));
        self.red = self
            .red
            .saturating_add(count(if direct { v.total() } else { v.at }));
        self.blue = self
            .blue
            .saturating_add(count(if direct { 0 } else { v.regular }));
        self.tags = self.tags.saturating_add(count(v.at));
    }
    pub fn tray(self, mode: u8) -> i64 {
        match mode {
            2 => self.red,
            3 => self.tags,
            4 => i64::from(self.total > 0),
            5 => 0,
            _ => self.total,
        }
    }
}
#[derive(Default)]
pub struct Index {
    // Only classification, identifiers and timestamps, never the post body.
    entries: HashMap<String, HashMap<String, (i64, i64, usize)>>,
    checked: HashMap<String, (i64, i64, i64, Instant)>,
    next: Option<Instant>,
}
impl Index {
    pub(super) fn reconnect(&mut self) {
        self.next = None;
        self.checked.retain(|_, v| v.1 >= 0);
    }
    pub(super) fn clear_checks(&mut self) {
        self.checked.clear();
        self.next = None;
        for entries in self.entries.values_mut() {
            entries.retain(|_, v| v.2 != TEAM);
        }
    }
    pub(super) fn failed(&mut self, id: &str) {
        if let Some(row) = self.checked.get_mut(id) {
            row.1 = -1;
        }
    }
    pub(super) fn remove(&mut self, id: &str) {
        self.entries.remove(id);
        self.checked.remove(id);
    }
    pub(super) fn prune(&mut self, members: &HashMap<String, Membership>, extra: &Extra) {
        let mut keep: HashSet<&str> = HashSet::new();
        for t in extra.unread_topics() {
            keep.insert(&t.id);
        }
        self.entries.retain(|key, bucket| {
            if keep.contains(key.as_str()) {
                return true;
            }
            if let Some(m) = members.get(key) {
                bucket.retain(|_, v| v.0 > m.last_viewed_at);
                return !bucket.is_empty();
            }
            false
        });
    }
    pub(super) fn forget(&mut self, id: &str) {
        for bucket in self.entries.values_mut() {
            bucket.remove(id);
        }
    }
    fn count(&self, cfg: &Config, key: &str, edge: i64) -> i64 {
        self.entries.get(key).map_or(0, |m| {
            m.values()
                .filter(|(at, _, kind)| *at > edge && cfg.accepts(*kind))
                .count() as i64
        })
    }
}
impl Chat {
    pub fn mention_target(&self, ch: &Channel) -> Option<String> {
        let first = |key: &str, edge: i64| {
            self.evidence
                .entries
                .get(key)?
                .iter()
                .filter(|(_, v)| v.0 > edge && self.signals.accepts(v.2))
                .map(|(id, v)| (v.0, id))
                .min()
        };
        let at = if self.signals_for(ch).at > 0 {
            first(&ch.id, self.members.get(&ch.id)?.last_viewed_at)
        } else {
            None
        };
        at.into_iter()
            .chain(
                self.extra
                    .unread_topics()
                    .filter(|t| {
                        t.post.as_ref().is_some_and(|p| p.channel_id == ch.id)
                            && self.thread_signals(t).at > 0
                    })
                    .filter_map(|t| first(&t.id, t.last_viewed_at)),
            )
            .min()
            .map(|(_, id)| id.clone())
    }

    pub fn policy(&self, ch: &str) -> Override {
        self.signals.get(&self.dm_scope, ch)
    }
    pub fn is_muted(&self, ch: &str) -> bool {
        self.muted_member(ch, self.members.get(ch))
    }
    fn muted_member(&self, ch: &str, member: Option<&Membership>) -> bool {
        if member.is_some_and(|m| m.notify_props["mark_unread"] == "mention") {return true;}
        let local = self.policy(ch);
        local.until > 0 && local.paused(now())
    }
    pub fn classify(&self, p: &Post) -> usize {
        let wide = self.members.get(&p.channel_id).is_none_or(|m| {
            !matches!(
                m.notify_props["ignore_channel_mentions"].as_str(),
                Some("on" | "true")
            )
        }) && self.me.notify_props["channel"] != "false";
        navigation::classify(
            &p.message,
            &self.me.username,
            &self.navigator.member,
            wide,
            self.me.notify_props["mention_keys"].as_str().unwrap_or(""),
        )
    }
    pub fn track_signal(&mut self, p: &Post) {
        if p.id.is_empty()
            || p.user_id == self.me.id
            || p.system_notice()
            || p.delete_at != 0
            || self.removals.contains(&p.id)
        {
            return;
        }
        let ev = self.classify(p);
        let key = if !p.root_id.is_empty() && self.extra.crt && !self.inline(&p.channel_id) {
            &p.root_id
        } else {
            &p.channel_id
        };
        if ev == CHANNEL && !self.evidence.entries.contains_key(key) {
            return;
        }
        if self.evidence.entries.len() >= 1024 && !self.evidence.entries.contains_key(key) {
            self.evidence.prune(&self.members, &self.extra);
            if self.evidence.entries.len() >= 1024 {
                return;
            }
        }
        let m = self.evidence.entries.entry(key.clone()).or_default();
        if m.get(&p.id).is_some_and(|v| v.1 > p.update_at) {
            return;
        }
        if ev == CHANNEL {
            m.remove(&p.id);
            return;
        }
        if m.len() >= 1024
            && !m.contains_key(&p.id)
            && let Some(k) = m.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| k.clone())
        {
            m.remove(&k);
        }
        m.insert(p.id.clone(), (p.create_at, p.update_at, ev));
    }
    fn classified(&self, key: &str, muted: bool, edge: i64, n: i64, dm: bool, thread: bool) -> Counts {
        let cfg = &self.signals;
        let at = if n <= 0 || muted && !cfg.muted_at || thread && !cfg.thread_at {
            0
        } else if dm && cfg.dm_at {
            n
        } else {
            self.evidence.count(cfg, key, edge).min(n)
        };
        Counts {
            regular: n - at,
            at,
            muted,
            dm,
        }
    }
    pub fn signals_for(&self, ch: &Channel) -> Counts {
        let Some(m) = self.members.get(&ch.id) else {
            return Counts::default();
        };
        self.classified(
            &ch.id,
            self.muted_member(&ch.id, Some(m)),
            m.last_viewed_at,
            self.unread_values(ch, m).0,
            ch.kind == "D",
            false,
        )
    }
    pub fn thread_signals(&self, t: &Thread) -> Counts {
        let Some(post) = &t.post else { return Counts::default() };
        let ch = &post.channel_id;
        if post.delete_at != 0 || self.removals.contains(&t.id)
            || self.removals.contains(&post.id) || !self.members.contains_key(ch) {
            return Counts::default();
        }
        self.classified(
            &t.id,
            self.is_muted(ch),
            t.last_viewed_at,
            t.unread_replies.max(t.unread_mentions).max(0),
            false,
            true,
        )
    }
    pub fn thread_totals(&self) -> HashMap<&str, Counts> {
        let mut out: HashMap<&str, Counts> = HashMap::new();
        if self.extra.crt {
            let mut seen = HashSet::new();
            let mut unread = self.extra.unread_topics().peekable();
            if unread.peek().is_none() { return out; }
            let inline = self.inline_dm.then(|| self.channels.iter()
                .filter(|ch| self.peer_dialog(ch))
                .map(|ch| ch.id.as_str()).collect::<HashSet<_>>());
            for t in unread {
                if let Some(p) = &t.post
                    && !inline.as_ref().is_some_and(|ids| ids.contains(p.channel_id.as_str()))
                    && seen.insert(&t.id)
                {
                    out.entry(&p.channel_id)
                        .or_default()
                        .combine(self.thread_signals(t));
                }
            }
        }
        out
    }
    pub fn topic_count(&self) -> i64 {
        let mut seen = HashSet::new();
        self.extra
            .unread_topics()
            .filter(|t| {
                t.post.as_ref().is_some_and(|p| {
                    !self.inline(&p.channel_id) && self.members.contains_key(&p.channel_id)
                }) && seen.insert(&t.id)
                    && self.thread_signals(t).visible(&self.signals).total() > 0
            })
            .count() as i64
    }
    #[cfg(test)]
    pub fn tray_total(&self) -> i64 {
        self.total_for(self.signals.tray)
    }
    pub fn total_for(&self, mode: u8) -> i64 {
        self.shell_totals(None,false)[mode.min(5) as usize]
    }
    pub fn shell_totals(&self,skip:Option<&HashSet<String>>,inbox:bool)->[i64;6]{
        let cfg = &self.signals;
        let restrict=inbox && !cfg.shell_all;
        let mut summary = Tally::default();
        let mut messages = 0i64;
        let threads = self.thread_totals();
        let mut seen = HashSet::new();
        for ch in &self.channels {
            if !seen.insert(&ch.id) || self.policy(&ch.id).skip_counts || (restrict && skip.is_some_and(|set|set.contains(&ch.id))) {
                continue;
            }
            let mut r = self.signals_for(ch);
            if (!restrict || cfg.thread_new) && let Some(t) = threads.get(ch.id.as_str()) {
                r.combine(*t)
            }
            let v = r.visible(cfg);
            summary.record(v, cfg, false);
            messages = messages.saturating_add(v.total());
        }
        [summary.total,messages,summary.red,summary.tags,summary.tray(4),0]
    }
}

// One bounded look-up per changed unread snapshot. No history crawl or background polling.
impl Controller {
    pub(super) fn check_mentions(&mut self) {
        let c = &self.chat;
        if !self.foreground
            || !c.online
            || self.running("alert-evidence")
            || c.evidence.next.is_some_and(|t| t > Instant::now())
        {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        if c.evidence.checked.len() > 4096 {
            self.chat
                .evidence
                .checked
                .retain(|_, v| v.3.elapsed().as_secs() < 600);
            self.chat.evidence.next = Some(Instant::now() + Duration::from_secs(30));
            return;
        }
        let snapshot = |key: &String, edge: i64, count: i64, last: i64| {
            c.evidence.checked.get(key).is_none_or(|(a, b, d, t)| {
                (*a, *b, *d) != (edge, count, last) && t.elapsed().as_secs() >= 30
            })
        };
        let job = c
            .channels
            .iter()
            .find_map(|ch| {
                let m = c.members.get(&ch.id)?;
                let n = c.mentions(ch);
                if ch.kind == "D"
                    && (c.signals.dm_at
                        || c.unread_count(ch) == 1
                            && c.preview_post(ch)
                                .is_some_and(|p| p.create_at >= ch.last_post_at))
                {
                    return None;
                }
                if n <= 0
                    || c.unread_count(ch) == 0
                    || ch.id == c.current
                    || !snapshot(&ch.id, m.last_viewed_at, n, ch.last_post_at)
                    || c.evidence.count(&c.signals, &ch.id, m.last_viewed_at) >= n
                {
                    return None;
                }
                Some((
                    ch.id.clone(),
                    false,
                    c.collapsed(ch),
                    m.last_viewed_at,
                    n,
                    ch.last_post_at,
                    ch.id.clone(),
                ))
            })
            .or_else(|| {
                c.extra.unread_topics().find_map(|t| {
                    let ch = &t.post.as_ref()?.channel_id;
                    if t.unread_mentions <= 0
                        || c.inline(ch)
                        || !snapshot(&t.id, t.last_viewed_at, t.unread_mentions, t.last_reply_at)
                    {
                        return None;
                    }
                    Some((
                        t.id.clone(),
                        true,
                        true,
                        t.last_viewed_at,
                        t.unread_mentions,
                        t.last_reply_at,
                        ch.clone(),
                    ))
                })
            });
        let Some((id, thread, collapsed, edge, n, last, ch)) = job else {
            self.chat.evidence.next = Some(Instant::now() + Duration::from_secs(5));
            return;
        };
        self.chat.evidence.next = Some(Instant::now() + Duration::from_secs(3));
        self.chat
            .evidence
            .checked
            .insert(id.clone(), (edge, n, last, Instant::now()));
        self.ctx.request_repaint_after(Duration::from_secs(3));
        let scope = self.chat.dm_scope.clone();
        self.run("alert-evidence", async move {
            let data = if thread {
                api.thread_page(&id, None).await
            } else {
                api.channel_page(&id, None, collapsed).await
            };
            Ok(Reply::Evidence(
                scope,
                id.clone(),
                data.ok().map(|posts| {
                    posts
                        .into_iter()
                        .filter(|p| {
                            p.channel_id == ch
                                && p.create_at > edge
                                && if thread {
                                    p.root_id == id
                                } else {
                                    !collapsed || p.root_id.is_empty()
                                }
                        })
                        .collect()
                }),
            ))
        });
    }
}
