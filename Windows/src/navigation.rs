//! Short-lived per-account navigation snapshots. No message bodies are kept here.
use super::*;
use pulldown_cmark::{Event as E, Parser, Tag, TagEnd};

use std::ops::Range;

pub fn names(text: &str) -> Vec<(Range<usize>, String)> {
    let mut hits = vec![];
    for (at, _) in text.match_indices('@') {
        if text[..at]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace() && !"([{\"'«“„,;:".contains(c))
        {
            continue;
        }
        let tail = &text[at + 1..];
        let len = tail
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || b"._-".contains(b))
            .count();
        let name = tail[..len].trim_end_matches('.');
        if !name.is_empty() && name.len() <= 64 && !tail[len..].starts_with(['@', '/']) {
            hits.push((at..at + 1 + name.len(), name.to_lowercase()))
        }
    }
    hits
}
#[derive(Default)]
pub struct Navigator {
    pub groups: HashMap<String, GroupRef>,
    pub(super) member: HashSet<String>,
    pub group: Option<String>,
    pub people: Vec<User>,
    pub group_more: bool,
    pub group_filter: String,
    pub(super) group_page: usize,
    pub group_denied: bool,

    pub(super) channel: String,
    snapshot: i64,
    pane: Vec<Target>,
    seen: HashSet<String>,
    entered: [HashMap<String, Instant>; 2],
    pub(super) pending: Option<String>,
    pub loading: bool,
}
#[derive(Clone, Debug)]
pub(super) struct Target {
    pub id: String,
    root: String,
    at: i64,
    mention: bool,
}
impl Target {
    fn new(p: &Post, thread: bool, mention: bool) -> Self {
        Self {
            id: p.id.clone(),
            root: if thread {
                p.root_id.clone()
            } else {
                String::new()
            },
            at: p.create_at,
            mention,
        }
    }
}
pub(super) fn classify(
    text: &str,
    login: &str,
    groups: &HashSet<String>,
    wide: bool,
    keys: &str,
) -> usize {
    use alerts::*;
    if !text.contains('@') && keys.is_empty() {
        return CHANNEL;
    }
    let mut depth = 0u32;
    let mut best = CHANNEL;
    for event in Parser::new(text) {
        match event {
            E::Start(
                Tag::CodeBlock(_) | Tag::Link { .. } | Tag::Image { .. } | Tag::BlockQuote(_),
            ) => depth += 1,
            E::End(TagEnd::CodeBlock | TagEnd::Link | TagEnd::Image | TagEnd::BlockQuote(_)) => {
                depth = depth.saturating_sub(1)
            }
            E::Text(s) if depth == 0 => {
                for (_, n) in names(&s) {
                    if n.eq_ignore_ascii_case(login) {
                        return PERSONAL;
                    }
                    if groups.contains(&n) {
                        best = TEAM
                    } else if wide
                        && best != TEAM
                        && matches!(n.as_str(), "channel" | "all" | "here")
                    {
                        best = WIDE
                    }
                }
                if best == CHANNEL
                    && !keys.is_empty()
                    && keys.split(',').map(str::trim).any(|k| {
                        !k.is_empty()
                            && !k.starts_with('@')
                            && s.split(|c: char| !c.is_alphanumeric() && c != '_')
                                .any(|w| w.eq_ignore_ascii_case(k))
                    })
                {
                    best = KEYWORD
                }
            }
            _ => {}
        }
    }
    best
}
struct Rules {
    me: String,
    login: String,
    groups: HashSet<String>,
    wide: bool,
    known: HashSet<String>,
    direct: bool,
    keys: String,
    dm_at: bool,
    thread_at: bool,
}
impl Rules {
    fn matched(&self, p: &Post) -> bool {
        if !self.thread_at && !p.root_id.is_empty() {
            return false;
        }
        if self.direct && self.dm_at {
            return true;
        }
        let kind = classify(
            &p.message,
            &self.login,
            &self.groups,
            self.wide && !self.direct,
            &self.keys,
        );
        kind != alerts::CHANNEL && (kind != alerts::TEAM || !self.direct)
    }
}
fn select(list: &mut Vec<Target>, n: usize, m: usize, known: &HashSet<String>) {
    list.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    list.dedup_by(|a, b| a.id == b.id);
    if list.len() > n {
        list.drain(..list.len() - n);
    }
    let mut left = m.saturating_sub(list.iter().filter(|v| known.contains(&v.id)).count());
    for t in list.iter_mut().rev() {
        if t.mention && !known.contains(&t.id) {
            t.mention = left > 0;
            left = left.saturating_sub(1);
        }
    }
}
impl Chat {
    pub(super) fn paged_targets(&mut self, posts: &[Post]) {
        let edge = self.extra.unread;
        if edge == 0 || self.navigator.channel != self.current {
            return;
        }
        let mut batch = Vec::new();
        for p in posts {
            if p.channel_id == self.current
                && p.create_at > edge
                && !p.kind.starts_with("system_")
                && p.delete_at == 0
                && p.user_id != self.me.id
                && (p.root_id.is_empty() || self.inline(&self.current))
                && !self.removals.contains(&p.id)
            {
                batch.push(Target::new(
                    p,
                    false,
                    self.signals.accepts(self.classify(p)),
                ));
            }
        }
        self.navigator.merge(batch);
    }
}
impl Navigator {
    #[cfg(test)]
    pub(crate) fn qa_targets(&mut self, unread: &Post, mention: &Post) {
        self.channel = unread.channel_id.clone();
        self.merge(vec![
            Target::new(unread, false, false),
            Target::new(mention, false, true),
        ]);
    }
    pub fn counts(&self) -> (usize, usize) {
        (
            self.pane.iter().filter(|t| t.mention).count(),
            self.pane.iter().filter(|t| t.root.is_empty()).count(),
        )
    }
    pub(super) fn merge(&mut self, mut targets: Vec<Target>) {
        let mut ids: HashSet<_> = self.pane.iter().map(|t| t.id.clone()).collect();
        for t in targets.iter().filter(|t| t.mention && ids.contains(&t.id)) {
            if let Some(old) = self.pane.iter_mut().find(|x| x.id == t.id) {
                old.mention = true
            }
        }
        targets.retain(|t| !self.seen.contains(&t.id) && ids.insert(t.id.clone()));
        self.pane.extend(targets);
        self.pane.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    }
    pub(super) fn read_through(&mut self, at: i64, threads: bool) {
        self.pane.retain(|entry| {
            if entry.at > at || !threads && !entry.root.is_empty() {
                return true;
            }
            self.seen.insert(entry.id.clone());
            false
        });
    }
    pub(super) fn remove(&mut self, id: &str) {
        self.seen.insert(id.into());
        self.pane.retain(|p| p.id != id);
        if !self.channel.is_empty() {
            self.seen.insert(id.into());
        }
    }
}
impl Controller {
    pub(super) fn fetch_groups(&mut self) {
        let Some(a) = self.api.clone() else { return };
        let me = self.chat.me.id.clone();
        let team = self.chat.team.clone();
        self.run("reference-groups", async move {
            let mut available = vec![];
            let mut mine = a.mention_groups(Some(&me), 0).await.unwrap_or_default();
            for page in 0..20 {
                let Ok(batch) = a.mention_groups(None, page).await else {
                    break;
                };
                let done = batch.len() < 100;
                available.extend(batch);
                if done {
                    break;
                }
            }
            let member = mine
                .iter()
                .filter_map(|v| v.name.as_ref().map(|s| s.to_lowercase()))
                .collect();
            available.append(&mut mine);
            Ok(Reply::Groups(team, available, member))
        });
    }
    pub fn show_group(&mut self, name: String, more: bool) {
        let Some(a) = self.api.clone() else { return };
        let nav = &mut self.chat.navigator;
        let Some(group) = nav.groups.get(&name) else {
            return;
        };
        let id = group.id.clone();
        if !more {
            nav.people.clear();
            nav.group_filter.clear();
            nav.group_page = 0;
            nav.group_denied = false;
        }
        nav.group_more = false;
        nav.group = Some(name.clone());
        let page = nav.group_page;
        self.run("reference-members", async move {
            Ok(Reply::GroupPeople(
                name,
                a.group_people(&id, page).await.ok(),
            ))
        })
    }
    pub fn hover_name(&mut self, name: String) {
        let Some(a) = self.api.clone() else { return };
        self.run("hover-name", async move {
            let found = a
                .username(&name)
                .await
                .ok()
                .filter(|u| u.username.eq_ignore_ascii_case(&name));
            Ok(Reply::Profiles(found.into_iter().collect()))
        });
    }
    pub fn follow_name(&mut self, name: String, direct: bool) {
        self.follow(if direct {
            links::Destination::Direct(name)
        } else {
            links::Destination::Profile(name)
        })
    }
    pub(super) fn arriving(&mut self, p: &Post) {
        if p.user_id == self.chat.me.id
            || p.delete_at != 0
            || p.kind.starts_with("system_")
            || self.chat.current != p.channel_id
        {
            return;
        }
        let thread =
            !p.root_id.is_empty() && self.chat.active().is_some_and(|ch| self.chat.collapsed(ch));
        let mention = self.chat.signals.accepts(self.chat.classify(p))
            || self.chat.signals.dm_at && self.chat.active().is_some_and(|v| v.kind == "D");
        let nav = &mut self.chat.navigator;
        if nav.channel != p.channel_id || p.create_at <= nav.snapshot {
            return;
        }
        if !thread || mention {
            nav.merge(vec![Target::new(p, thread, mention)])
        }
    }
    pub(super) fn checkpoint(&mut self) {
        let c = &self.chat;
        let Some(ch) = c.active() else { return };
        if c.navigator.channel == ch.id {
            return;
        }
        let id = ch.id.clone();
        let count = c.unread_count(ch) as usize;
        let mentions = c.mentions(ch).max(0) as usize;
        let member = c.members.get(&id);
        let edge = member.map_or(0, |m| m.last_viewed_at);
        let end = ch.last_post_at;
        let collapsed = c.collapsed(ch);
        let threads = c
            .extra
            .unread_topics()
            .filter(|t| {
                collapsed
                    && t.unread_mentions > 0
                    && t.post.as_ref().is_some_and(|p| p.channel_id == id)
            })
            .map(|t| {
                (
                    t.id.clone(),
                    t.unread_replies.max(t.unread_mentions) as usize,
                    t.unread_mentions as usize,
                )
            })
            .collect::<Vec<_>>();
        let nav = &c.navigator;
        let rules = Rules {
            me: c.me.id.clone(),
            login: c.me.username.to_lowercase(),
            keys: if c.signals.keywords_at {
                c.me.notify_props["mention_keys"]
                    .as_str()
                    .unwrap_or("")
                    .into()
            } else {
                String::new()
            },
            dm_at: c.signals.dm_at,
            thread_at: c.signals.thread_at,
            wide: c.signals.wide_at
                && member.is_none_or(|m| {
                    m.notify_props["ignore_channel_mentions"] != "on"
                        && m.notify_props["ignore_channel_mentions"] != "true"
                })
                && c.me.notify_props["channel"] != "false",
            groups: if c.signals.group_at {
                nav.member.clone()
            } else {
                HashSet::new()
            },
            known: HashSet::new(),
            direct: ch.kind == "D",
        };
        self.cancel("missed");
        let nav = &mut self.chat.navigator;
        nav.channel = id.clone();
        nav.snapshot = end;
        nav.pane.clear();
        nav.seen.clear();
        nav.entered = Default::default();
        nav.pending = None;
        nav.loading = false;
        self.chat.extra.unread = if count > 0 { edge.max(1) } else { 0 };
        let Some(api) = self.api.clone() else { return };
        if count == 0 && threads.is_empty() {
            return;
        }
        nav.loading = true;
        self.run("missed", async move {
            let mut all = vec![];
            for (root, n, m) in std::iter::once((String::new(), count, mentions)).chain(threads) {
                if n == 0 {
                    continue;
                }
                let mut list = Vec::new();
                let mut cursor: Option<(String, i64)> = None;
                let thread = !root.is_empty();
                // Do not crawl a whole channel on entry. The viewport pages from the server boundary.
                for _ in 0..3 {
                    let page = if thread {
                        api.thread_page(&root, cursor.as_ref().map(|(p, ts)| (p.as_str(), *ts)))
                            .await
                    } else {
                        api.channel_page(&id, cursor.as_ref().map(|p| p.0.as_str()), collapsed)
                            .await
                    };
                    let Ok(batch) = page else { break };
                    let oldest = batch
                        .iter()
                        .filter(|p| p.id != root)
                        .min_by_key(|p| p.create_at)
                        .map(|p| (p.id.clone(), p.create_at));
                    for p in &batch {
                        if p.channel_id != id
                            || p.user_id == rules.me
                            || p.delete_at != 0
                            || p.kind.starts_with("system_")
                        {
                            continue;
                        }
                        if thread {
                            if p.root_id != root {
                                continue;
                            }
                        } else if p.create_at <= edge
                            || p.create_at > end && end > 0
                            || collapsed && !p.root_id.is_empty()
                        {
                            continue;
                        }
                        list.push(Target::new(p, thread, rules.matched(p)));
                    }
                    if oldest.is_none()
                        || cursor == oldest
                        || list.len() >= n
                        || !thread && oldest.as_ref().is_some_and(|v| v.1 <= edge)
                        || batch.len() < PAGE
                    {
                        break;
                    }
                    cursor = oldest;
                }
                select(&mut list, n, if thread { m } else { n }, &rules.known);
                if thread {
                    list.retain(|v| v.mention)
                }
                all.extend(list);
            }
            Ok(Reply::Missed(id, all))
        });
    }
    pub fn go_missed(&mut self, at: bool) {
        let Some(t) = self
            .chat
            .navigator
            .pane
            .iter()
            .find(|t| if at { t.mention } else { t.root.is_empty() })
            .cloned()
        else {
            return;
        };
        if t.root.is_empty() {
            self.jump(t.id)
        } else {
            self.thread(t.root);
            self.chat.navigator.pending = Some(t.id);
        }
    }
    pub fn note_visible(&mut self, thread: bool, indices: &[usize], focused: bool) {
        let c = &mut self.chat;
        let nav = &mut c.navigator;
        // Jump targets (including pinned replies) are independent of unread snapshots.
        if thread
            && let Some(id) = nav.pending.clone()
            && matches!(c.panel, Panel::Thread(_))
        {
            if c.results.iter().any(|p| p.id == id) {
                c.thread_ui.jump = Some(id);
                nav.pending = None;
                self.ctx.request_repaint();
            } else if !self.jobs.contains_key("panel") && !c.thread_ui.failed {
                if c.extra.more_thread {
                    self.thread_page(true);
                    return;
                } else {
                    nav.pending = None;
                }
            }
        }
        if nav.channel != c.current {
            return;
        }
        let map = &mut nav.entered[usize::from(thread)];
        if !focused || c.parked_chat || !self.foreground || nav.pane.is_empty() || c.loading {
            map.clear();
            return;
        }
        let posts = if thread { &c.results } else { &c.feed.posts };
        let visible = indices
            .iter()
            .filter_map(|i| posts.get(*i))
            .map(|p| p.id.as_str())
            .collect::<HashSet<_>>();
        map.retain(|id, _| visible.contains(id.as_str()));
        nav.pane.retain(|t| {
            if !visible.contains(t.id.as_str()) {
                return true;
            }
            let start = map.entry(t.id.clone()).or_insert_with(Instant::now);
            if start.elapsed() < Duration::from_millis(850) {
                self.ctx.request_repaint_after(Duration::from_millis(100));
                true
            } else {
                nav.seen.insert(t.id.clone());
                false
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mention_rules_and_code() {
        let mut rules = Rules {
            me: "u".into(),
            keys: String::new(),
            dm_at: false,
            thread_at: true,
            login: "me".into(),
            groups: HashSet::from(["design".into()]),
            wide: false,
            known: HashSet::new(),
            direct: false,
        };
        for text in [
            "@channel @here @all",
            "other@me.com",
            "https://example.org/@me",
            "[@me](https://example.org)",
            "`@me`",
            "~~~\n@me\n~~~",
        ] {
            assert!(
                !rules.matched(&Post {
                    message: text.into(),
                    ..Default::default()
                }),
                "{text}"
            )
        }
        for text in ["**@ME**", "(@design)."] {
            assert!(rules.matched(&Post {
                message: text.into(),
                ..Default::default()
            }))
        }
        let mut dm = Post {
            id: "post".into(),
            message: "hello".into(),
            props: serde_json::json!({"mentions":["u"]}),
            ..Default::default()
        };
        rules.known.insert(dm.id.clone());
        rules.direct = true;
        assert!(!rules.matched(&dm));
        dm.message = "hello @me".into();
        assert!(rules.matched(&dm));
        rules.direct = false;
        rules.wide = true;
        assert!(rules.matched(&Post {
            message: "@channel".into(),
            ..Default::default()
        }));
    }
    #[test]
    fn long_unread_order() {
        let mut n = Navigator::default();
        let mut data = (1..=230)
            .rev()
            .map(|at| Target {
                id: at.to_string(),
                at,
                mention: at % 10 == 0,
                root: String::new(),
            })
            .collect::<Vec<_>>();
        select(&mut data, 167, 4, &HashSet::new());
        n.merge(data.clone());
        n.merge(data);
        assert_eq!(n.counts(), (4, 167));
        assert_eq!(n.pane[0].at, 64);
        n.remove("200");
        assert_eq!(n.counts(), (3, 166));
    }
}
