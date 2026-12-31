//! Reconcile our own unread position. Peer receipts belong to receipts.rs.
use super::*;

#[derive(Default)]
pub(super) struct ReadSync {
    front: bool,
    pub(super) last_check: Option<Instant>,
    pub(super) topics_dirty: bool,
    pub(super) gap: HashMap<String, i64>,
    audit_after: Option<Instant>,
    // Without a socket hint require a second, independent observation of
    // exactly the same rollback against the same local cursor.
    pub(super) confirm: HashMap<String, (Edge, Edge)>,
    // The deadline limits fast polling only. An error is never a successful
    // reconciliation, even when Retry-After outlasts this deadline.
    pub(super) explicit: HashMap<String, (i64, i64, Instant)>,
    next: Option<Instant>,
    pub(super) next_topics: Option<Instant>,
    hint: Option<Instant>,

    missing_members: Option<Instant>,
    retry_teams: bool,
    pub(super) list_error: Option<Error>,
    pub(super) previous_channels: HashSet<String>,
    retries: u8,
    pub(super) throttle: Option<Instant>,
    retry_after: Option<Instant>,
    // Reads completed while a list request was in flight. A *new* request
    // starts with an empty set so an explicit mark-unread still takes effect.
    pub(super) during_list: HashSet<String>,
}

impl ReadSync {
    pub(super) fn invalidate(&mut self, now: Instant) {
        self.hint.get_or_insert(now + Duration::from_millis(300));
    }
    pub(super) fn list_failure(&mut self, teams: bool, error: Error) {
        self.retry_teams = teams;
        self.list_error = Some(error);
        let delay = Duration::from_millis((750u64 << self.retries).min(60_000));
        self.retries = (self.retries + 1).min(7);
        let delay = if let Error::Rate(s) = error {
            delay.max(Duration::from_secs(s.clamp(1, 86400)))
        } else {
            delay
        };
        self.missing_members = Some(Instant::now() + delay);
    }

    pub(super) fn membership_result(&mut self, complete: bool) {
        self.retry_teams = false;
        if complete {
            self.missing_members = None;
            self.retries = 0;
        } else {
            // With no membership records every channel appears read, so the
            // usual unread-only poll cannot repair a partial initial fetch.
            let delay = Duration::from_secs((2u64 << self.retries).min(60));
            self.retries = (self.retries + 1).min(5);
            self.missing_members = Some(Instant::now() + delay);
        }
    }

    fn due(&mut self, now: Instant, front: bool) -> Instant {
        if front && !self.front {
            self.invalidate(now);
        }
        self.front = front;
        let interval = if front { 30 } else { 120 };
        let next = *self.next.get_or_insert(now + Duration::from_secs(interval));
        self.hint
            .map_or(next, |h| h.min(next))
            .max(self.throttle.unwrap_or(now))
            .max(self.retry_after.unwrap_or(now))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Edge(i64, i64, i64, i64, Option<i64>);
impl Edge {
    const ABSENT: Self = Self(-1, -1, -1, -1, None);
    pub(super) fn write_to(self, m: &mut Membership) {
        (
            m.last_viewed_at,
            m.msg_count,
            m.msg_count_root,
            m.mention_count,
            m.mention_count_root,
        ) = (self.0, self.1, self.2, self.3, self.4);
    }
}
impl From<&Membership> for Edge {
    fn from(m: &Membership) -> Self {
        Self(
            m.last_viewed_at,
            m.msg_count,
            m.msg_count_root,
            m.mention_count,
            m.mention_count_root,
        )
    }
}

impl Controller {
    pub(crate) fn read_diagnostics(&self) -> (Option<Instant>, bool) {
        (
            self.read_sync.last_check,
            self.read_sync.retry_after.is_some() || self.read_sync.missing_members.is_some(),
        )
    }
    pub(super) fn remember_gap(&mut self) {
        if self.paused || !self.read_sync.gap.is_empty() {
            return;
        }
        for c in &self.chat.channels {
            if self.chat.members.contains_key(&c.id) {
                self.read_sync.gap.insert(c.id.clone(), c.last_post_at);
            }
        }
    }

    pub(super) fn recover_notices(&mut self) {
        if self.paused || !self.chat.online || self.read_sync.gap.is_empty() {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let gap = std::mem::take(&mut self.read_sync.gap);
        let team = self.chat.team.clone();
        let floor = alerts::now().saturating_sub(86_400_000);
        // Only previously accessible channels with genuinely newer activity.
        // Bound both the amount of traffic and the number of catch-up banners.
        let mut rooms = self
            .chat
            .channels
            .iter()
            .filter_map(|ch| {
                let since = (*gap.get(&ch.id)?).max(floor);
                let m = self.chat.members.get(&ch.id)?;
                (ch.last_post_at > since
                    && self.chat.unread_count(ch) > 0
                    && !m.muted()
                    && m.notify_props["desktop"] != "none")
                    .then(|| (ch.id.clone(), since))
            })
            .take(12)
            .collect::<Vec<_>>();
        if rooms.is_empty() {
            return;
        }
        self.run("catch-notices", async move {
            let mut candidates = Vec::new();
            for (id, after) in rooms.drain(..) {
                match api.history(&id, None).await {
                    Ok(rows) => {
                        let mut posts: Vec<_> = rows
                            .into_iter()
                            .filter(|p| {
                                p.create_at > after && p.delete_at == 0 && !p.system_notice()
                            })
                            .collect();
                        posts.sort_by_key(|p| std::cmp::Reverse(p.create_at));
                        candidates.extend(posts.into_iter().take(12).map(|p| (after, p)));
                    }
                    Err(Error::Expired | Error::Unauthorized | Error::Terms | Error::Rate(_)) => {
                        break;
                    }
                    Err(_) => continue,
                }
            }
            Ok(Reply::CatchNotices(team, candidates))
        });
    }

    pub(super) fn recover_notice(&mut self, after: i64, p: &Post) {
        let c = &self.chat;
        if p.create_at <= after
            || p.id.is_empty()
            || p.user_id.is_empty()
            || p.user_id == c.me.id
            || p.delete_at > 0
            || p.system_notice()
            || c.removals.contains(&p.id)
            || c.extra.seen.contains(&p.id)
            || c.extra.alerts.iter().any(|(id, _, _)| id == &p.channel_id)
            || !c.members.contains_key(&p.channel_id)
        {
            return;
        }
        let Some(ch) = c.channels.iter().find(|ch| ch.id == p.channel_id) else {
            return;
        };
        if c.unread_count(ch) == 0
            || p.create_at > ch.last_post_at
            || c.collapsed(ch) && !p.root_id.is_empty()
        {
            return;
        }
        self.notify_post(p, true);
    }

    pub(super) fn sync_reads(&mut self, now: Instant) {
        if self.paused || self.chat.me.id.is_empty() || (self.chat.channels.is_empty() && self.read_sync.missing_members.is_none()) {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        // An unavailable room must not stall read signals for every other room.
        let deadline = self.read_sync.due(now, self.foreground);
        let deadline = self
            .read_sync
            .missing_members
            .map_or(deadline, |at| at.min(deadline));
        if deadline > now {
            self.ctx.request_repaint_after(deadline - now);
            return;
        }
        if self.running("read-sync")
            || self.running("channels")
            || self.running("teams")
            || self.running("sidebar-unread")
            || self.running("sidebar-read")
        {
            // The job's completion wakes the controller.
            return;
        }
        if self.read_sync.missing_members.is_some_and(|t| t <= now) {
            if let Err(Error::Rate(wait)) = api.ready() {
                let delay = Duration::from_secs(wait.max(1));
                self.read_sync.missing_members = Some(now + delay);
                self.ctx.request_repaint_after(delay);
                return;
            }
            // Retry even if the channel list itself fails on this attempt.
            self.read_sync.missing_members = Some(now + Duration::from_secs(60));
            if self.read_sync.retry_teams { self.teams(); } else { self.channels(); }
            return;
        }
        let team = self.chat.team.clone();
        let me = self.chat.me.id.clone();
        self.read_sync
            .explicit
            .retain(|id, _| self.chat.members.contains_key(id));
        self.read_sync
            .confirm
            .retain(|id, _| self.chat.members.contains_key(id));
        let mut pending: HashMap<_, _> = self
            .chat
            .channels
            .iter()
            .filter(|ch| {
                self.read_sync.explicit.contains_key(&ch.id)
                    || self.read_sync.confirm.contains_key(&ch.id)
                    || !self.chat.members.contains_key(&ch.id)
                    || self.chat.unread_count(ch) > 0
            })
            .map(|ch| {
                (
                    ch.id.clone(),
                    self.chat
                        .members
                        .get(&ch.id)
                        .map_or(Edge::ABSENT, Edge::from),
                )
            })
            .collect();
        let sync = &mut self.read_sync;
        // A dropped post_unread has no locally unread channel to poll.
        // Reuse a single batch in the foreground, never one call per chat.
        // Give a targeted first read priority over the initial audit.
        // Do not immediately fetch a potentially stale replica right after
        // our own /view ACK. Socket-directed reads still proceed normally.
        let just_read = self
            .chat
            .reading
            .acknowledged
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(5));
        let audit = self.foreground
            && !just_read
            && sync.audit_after.is_none_or(|t| t <= now)
            && (pending.is_empty() || pending.len() > 1 || sync.audit_after.is_some());
        if audit {
            for ch in &self.chat.channels {
                if let Some(m) = self.chat.members.get(&ch.id) {
                    pending
                        .entry(ch.id.clone())
                        .or_insert_with(|| Edge::from(m));
                }
            }
            sync.audit_after = Some(now + Duration::from_secs(60));
        } else if self.foreground && sync.audit_after.is_none() {
            sync.audit_after = Some(now + Duration::from_secs(30));
        }
        sync.hint = None;
        let interval = Duration::from_secs(if self.foreground { 30 } else { 120 });
        sync.next = Some(now + interval);
        self.ctx.request_repaint_after(interval);
        // Thread cursor updates travel separately from channel views. Some
        // servers omit those socket events. Never interrupt pagination.
        if self.chat.extra.crt
            && !team.is_empty()
            && (self.read_sync.topics_dirty
                || (self.read_sync.next_topics.is_none_or(|t| t <= now)
                    && (self.chat.extra.unread_threads > 0
                        || self.chat.extra.unread_topics().next().is_some())))
            && !self.running("tracked")
            && !self.running("readthread")
            && !self.running("more_discussions")
            && !self.running("older-unread")
        {
            self.read_sync.topics_dirty = false;
            self.sync_thread_counts();
        }
        if self.read_sync.topics_dirty && self.chat.extra.crt && !team.is_empty() {
            self.read_sync.invalidate(now);
            self.ctx.request_repaint_after(Duration::from_millis(310));
        }
        if pending.is_empty() {
            return;
        }
        self.read_sync.throttle = Some(now + Duration::from_secs(3));
        if self
            .read_sync
            .explicit
            .values()
            .any(|&(_, _, until)| until > now)
        {
            self.read_sync.hint = self.read_sync.throttle;
            self.ctx.request_repaint_after(Duration::from_secs(3));
        }
        self.run("read-sync", async move {
            let result = if pending.len() == 1 {
                let key = pending.keys().next().unwrap();
                api.own_membership(key, &me).await.map(|row| vec![row])
            } else {
                api.members(&team).await
            };
            Ok(Reply::ReadSync(team, pending, result))
        });
    }

    pub(super) fn apply_reads(
        &mut self,
        team: String,
        pending: HashMap<String, Edge>,
        result: Result<Vec<Membership>>,
    ) {
        if self.chat.team != team || self.running("sidebar-unread") {
            return;
        }
        let rows = match result {
            Ok(rows) => rows,
            Err(e @ (Error::Expired | Error::Terms | Error::Unauthorized)) => {
                self.error("read-sync", e);
                return;
            }
            Err(e) => {
                let seconds = match e {
                    Error::Rate(s) => s.max(30),
                    _ => 30,
                };
                let delay = Duration::from_secs(seconds.min(3600));
                let retry = Instant::now() + delay;
                self.read_sync.retry_after = Some(retry);
                self.read_sync.hint = Some(retry);
                self.read_sync.audit_after = None;
                self.ctx.request_repaint_after(delay);
                return;
            }
        };
        self.read_sync.retry_after = None;
        let listing = self.running("channels");
        let c = &mut self.chat;
        let mut changed = false;
        // A duplicate in a single HTTP response is not a second confirmation.
        let mut observed_ids = HashSet::new();
        for m in rows {
            if !m.user_id.is_empty() && m.user_id != c.me.id { continue; }
            let id = &m.channel_id;
            let Some(before) = pending.get(id) else {
                continue;
            };
            if !m.valid_for(&c.me.id) || !observed_ids.insert(id.clone()) {
                continue;
            }
            let Some(old) = c.members.get_mut(id) else {
                if *before == Edge::ABSENT && c.channels.iter().any(|ch| ch.id == *id) {
                    if listing {
                        self.read_sync.during_list.insert(id.clone());
                    }
                    c.members.insert(id.clone(), m);
                    changed = true;
                }
                continue;
            };
            let sync = &mut self.read_sync;
            if Edge::from(&*old) != *before {
                sync.confirm.remove(id);
                continue;
            }
            let now = Instant::now();
            let next = Edge::from(&m);
            let observed = sync.confirm.remove(id);
            let direct = sync.explicit.get(id).copied();
            let mut explicit =
                direct.is_some_and(|(at, count, _)| m.last_viewed_at == at && m.msg_count == count);
            if !explicit && direct.is_some_and(|(_, _, until)| until <= now) {
                // A valid but different cursor after the grace period supersedes
                // the hint. A stale response alone must not undo a local read.
                sync.explicit.remove(id);
            }
            if !explicit
                && direct.is_none()
                && self.foreground
                && !listing
                && m.user_id == c.me.id
                && m.last_viewed_at < old.last_viewed_at
                && m.msg_count < old.msg_count
                && m.msg_count_root <= old.msg_count_root
                && !self.jobs.contains_key("view")
                && !self.jobs.contains_key("sidebar-read")
            {
                if observed == Some((*before, next)) {
                    explicit = true;
                } else {
                    sync.confirm.insert(id.clone(), (*before, next));
                    sync.invalidate(now);
                    self.ctx.request_repaint_after(Duration::from_millis(310));
                    continue;
                }
            }
            if explicit {
                self.read_sync.explicit.remove(id);
                c.desk.anchors.remove(id);
                if c.current == *id {
                    // A remote mark should survive a currently open foreground
                    // view. Returning intentionally to a background view may read it.
                    c.keep_unread |= self.foreground;
                    c.reading.last = None;
                    c.extra.unread = m.last_viewed_at;
                }
                if self.foreground && c.split.id == *id {
                    if let Some(ch) = c.channels.iter().find(|ch| ch.id == *id) {
                        c.manual_side_unread = Some((c.split.token, ch.last_post_at));
                    }
                }
            } else if m.last_viewed_at < old.last_viewed_at
                || m.msg_count < old.msg_count
                || m.msg_count_root < old.msg_count_root
                || Edge::from(&m) == *before
            {
                continue;
            }
            if !explicit && m.last_viewed_at > old.last_viewed_at {
                self.read_sync.explicit.remove(id);
            }
            if !explicit
                && m.last_viewed_at == old.last_viewed_at
                && (m.mention_count > old.mention_count
                    || m.mention_count_root.unwrap_or(0) > old.mention_count_root.unwrap_or(0))
            {
                continue;
            }
            if listing {
                self.read_sync.during_list.insert(id.clone());
            }
            Edge::from(&m).write_to(old);
            changed = true;
            if c.current == *id {
                if !explicit {
                    c.navigator.read_through(m.last_viewed_at, false);
                }
                if c.active().is_some_and(|ch| c.unread_count(ch) == 0) {
                    c.extra.unread = 0;
                    if m.last_viewed_at > before.0 {
                        c.keep_unread = false;
                    }
                } else if c.extra.unread > 0 {
                    c.extra.unread = m.last_viewed_at;
                }
                c.feed.version += 1;
            }
        }
        if !pending.is_empty() && observed_ids.len() == pending.len() {
            self.read_sync.last_check = Some(Instant::now());
        }
        if changed {
            self.ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    #[test]
    fn account_without_teams_restores_only_listed_drafts_without_polling_forever() {
        let mut s = state();
        s.chat.team.clear();
        let id = s.chat.current.clone();
        *s.chat.drafts.text(&id) = "local".into();
        *s.chat.drafts.text("other") = "unverified".into();
        s.chat.hold_drafts(None);
        let channels = vec![s.chat.channels[0].clone()];
        s.apply(Reply::Channels(String::new(), channels, Some(vec![])));
        assert_eq!(s.chat.drafts.get(&id), "local");
        assert!(!s.chat.drafts.has("other"));
        assert!(s.read_sync.missing_members.is_none());
        assert!(s.chat.members.is_empty());
    }

    #[test]
    fn initial_channel_list_missing_a_joined_room_schedules_reload() {
        let mut s = state();
        let team = s.chat.team.clone();
        assert!(!team.is_empty());
        s.chat.channels.clear();
        s.chat.current.clear();
        s.apply(Reply::Channels(team, vec![], Some(vec![Membership {
            channel_id: "missing".into(), ..Default::default()
        }])));
        assert!(s.read_sync.missing_members.is_some());
    }

    #[test]
    fn empty_list_retry_backs_off_and_stops_on_denial() {
        let mut s = state();
        s.chat.channels.clear();
        s.error("teams", Error::Server(503));
        let first = s.read_sync.missing_members.unwrap();
        assert!(s.read_sync.retry_teams);
        s.error("channels", Error::Server(503));
        assert!(s.read_sync.missing_members.unwrap() > first);
        assert!(!s.read_sync.retry_teams);
        s.error("channels", Error::Forbidden);
        assert!(s.read_sync.missing_members.is_none());
    }

    #[test]
    fn retry_missing_members_even_without_an_unread_count() {
        let mut s = state();
        s.chat.members.clear();
        let team = s.chat.team.clone();
        let channels = s.chat.channels.clone();
        s.apply(Reply::Channels(team.clone(), channels.clone(), None));
        let first = s.read_sync.missing_members.unwrap();
        s.apply(Reply::Channels(team.clone(), channels.clone(), None));
        assert!(s.read_sync.missing_members.unwrap() > first);
        s.apply(Reply::Channels(team, channels, Some(vec![seen("a", 9)])));
        assert!(s.read_sync.missing_members.is_none());
        assert_eq!(s.read_sync.retries, 0);
    }

    fn state() -> Controller {
        let mut s = Controller::new(Default::default(), false);
        s.isolated = true;
        let c = &mut s.chat;
        c.me.id = "u".repeat(26);
        c.team = "t".repeat(26);
        c.current = "a".repeat(26);
        for key in ["a", "b"] {
            let id = key.repeat(26);
            c.channels.push(Channel {
                id: id.clone(),
                kind: if key == "a" { "D" } else { "O" }.into(),
                total_msg_count: 12,
                total_msg_count_root: 12,
                last_post_at: 120,
                last_root_post_at: 120,
                ..Default::default()
            });
            c.members.insert(
                id.clone(),
                Membership {
                    channel_id: id,
                    msg_count: 9,
                    msg_count_root: 9,
                    last_viewed_at: 90,
                    mention_count: 1,
                    ..Default::default()
                },
            );
        }
        s
    }
    fn seen(key: &str, n: i64) -> Membership {
        Membership {
            channel_id: key.repeat(26),
            msg_count: n,
            msg_count_root: n,
            last_viewed_at: n * 10,
            ..Default::default()
        }
    }
    fn snapshot(s: &Controller) -> HashMap<String, Edge> {
        s.chat
            .members
            .iter()
            .map(|(id, m)| (id.clone(), Edge::from(m)))
            .collect()
    }
    #[test]
    fn explicit_remote_unread_requires_confirmed_membership() {
        let mut s = state();
        s.foreground = false;
        let team = s.chat.team.clone();
        let id = s.chat.current.clone();
        s.live_event(Event::ExplicitUnread(id.clone(), 80, 8));
        let pending = snapshot(&s);
        let mut other = seen("a", 8);
        other.user_id = "z".repeat(26);
        s.apply_reads(team.clone(), pending.clone(), Ok(vec![other, seen("a", 7)]));
        assert_eq!(s.chat.members[&id].msg_count, 9);
        s.apply_reads(team.clone(), pending, Ok(vec![seen("a", 8)]));
        assert_eq!(s.chat.members[&id].msg_count, 8);
        assert!(!s.chat.keep_unread && !s.read_sync.explicit.contains_key(&id));
        let snapshot = snapshot(&s);
        s.apply_reads(team, snapshot, Ok(vec![seen("a", 7)]));
        assert_eq!(s.chat.members[&id].msg_count, 8);
    }
    #[test]
    fn live23_read_sync_uses_own_snapshot_not_socket_counts() {
        let mut s = state();
        let team = s.chat.team.clone();
        let view = snapshot(&s);
        let id = s.chat.current.clone();
        s.live_event(Event::Viewed(id.clone()));
        assert_eq!(s.chat.unread_count(&s.chat.channels[0]), 3);
        s.apply_reads("other".into(), view.clone(), Ok(vec![seen("a", 12)]));
        s.apply_reads(team.clone(), view.clone(), Err(Error::Network));
        assert_eq!(s.chat.unread_count(&s.chat.channels[0]), 3);
        s.chat.channels[0].total_msg_count += 1;
        s.chat.channels[0].total_msg_count_root += 1;
        s.apply_reads(team.clone(), view.clone(), Ok(vec![seen("a", 12)]));
        assert_eq!(s.chat.unread_count(&s.chat.channels[0]), 1);
        assert_eq!(s.chat.unread_count(&s.chat.channels[1]), 3);
        s.apply_reads(team.clone(), view, Ok(vec![seen("a", 10)]));
        assert_eq!(s.chat.unread_count(&s.chat.channels[0]), 1);
        let pending = snapshot(&s);
        s.finish_unread(team.clone(), seen("a", 8));
        s.apply_reads(team, pending, Ok(vec![seen("a", 13)]));
        assert!(s.chat.keep_unread);
        assert_eq!(s.chat.unread_count(&s.chat.channels[0]), 5);
    }
    #[test]
    fn read27_late_list_keeps_read_and_new_policy_then_allows_explicit_unread() {
        let mut s = state();
        let team = s.chat.team.clone();
        let id = s.chat.current.clone();
        s.chat.channels[1].team_id = team.clone();
        let list = s.chat.channels.clone();
        s.run("channels", std::future::pending());
        s.apply_reads(team.clone(), snapshot(&s), Ok(vec![seen("a", 12)]));
        s.cancel("channels");
        let mut stale = seen("a", 9);
        stale.notify_props = serde_json::json!({"mark_unread":"mention"});
        s.apply(Reply::Channels(
            team.clone(),
            list.clone(),
            Some(vec![stale]),
        ));
        assert_eq!(s.chat.members[&id].msg_count, 12);
        assert!(s.chat.unread_summary(s.chat.active().unwrap()).2);
        assert_eq!(s.chat.members.len(), 2);
        s.apply(Reply::Channels(team, list, Some(vec![seen("a", 8)])));
        assert_eq!(s.chat.members[&id].msg_count, 8);
    }

    #[test]
    fn read27_member_retry_only_restores_an_existing_channel() {
        let mut s = state();
        s.chat.members.clear();
        let missing = ["a", "z"]
            .into_iter()
            .map(|k| (k.repeat(26), Edge::ABSENT))
            .collect();
        s.apply_reads(
            s.chat.team.clone(),
            missing,
            Ok(vec![seen("a", 10), seen("z", 10)]),
        );
        assert_eq!(s.chat.members.len(), 1);
        assert_eq!(s.chat.unread_count(s.chat.active().unwrap()), 2);
    }
    #[test]
    fn rollback_needs_two_requests_and_no_newer_local_action() {
        let mut s = state();
        s.foreground = true;
        let team = s.chat.team.clone();
        let id = s.chat.current.clone();
        let mut row = seen("a", 8);
        row.user_id = s.chat.me.id.clone();
        let older = snapshot(&s);
        s.apply_reads(
            team.clone(),
            older.clone(),
            Ok(vec![row.clone(), row.clone()]),
        );
        assert_eq!(s.chat.members[&id].msg_count, 9);
        s.chat.members.get_mut(&id).unwrap().msg_count = 10;
        s.apply_reads(team.clone(), older, Ok(vec![row.clone()]));
        assert_eq!(s.chat.members[&id].msg_count, 10);
        let fresh = snapshot(&s);
        s.apply_reads(team.clone(), fresh.clone(), Ok(vec![row.clone()]));
        assert_eq!(s.chat.members[&id].msg_count, 10);
        s.apply_reads(team, fresh, Ok(vec![row]));
        assert_eq!(s.chat.members[&id].msg_count, 8);
        assert!(s.chat.keep_unread);
    }
    #[test]
    fn pending_mark_survives_retry_after_beyond_fast_poll_window() {
        let mut s = state();
        let id = s.chat.current.clone();
        let team = s.chat.team.clone();
        s.live_event(Event::ExplicitUnread(id.clone(), 80, 8));
        s.apply_reads(team.clone(), snapshot(&s), Err(Error::Rate(90)));
        let now = Instant::now();
        assert!(s.read_sync.due(now, true) >= now + Duration::from_secs(89));
        s.read_sync.explicit.get_mut(&id).unwrap().2 = now - Duration::from_secs(1);
        s.apply_reads(team, snapshot(&s), Ok(vec![seen("a", 8)]));
        assert_eq!(s.chat.members[&id].msg_count, 8);
        assert!(!s.read_sync.explicit.contains_key(&id));
    }
    #[test]
    fn live23_read_sync_visibility_and_rate() {
        let mut sync = ReadSync::default();
        let now = Instant::now();
        assert_eq!(sync.due(now, false), now + Duration::from_secs(120));
        assert_eq!(sync.due(now, true), now + Duration::from_millis(300));
        sync.invalidate(now + Duration::from_millis(100));
        assert_eq!(sync.due(now, true), now + Duration::from_millis(300));
        sync.throttle = Some(now + Duration::from_secs(60));
        assert_eq!(sync.due(now, true), now + Duration::from_secs(60));
    }
    #[test]
    fn only_foreground_audits_quiet_chats_and_not_after_own_view() {
        let mut s = state();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        s.api = Some(Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap());
        for key in ["a", "b"] {
            s.chat.members.insert(key.repeat(26), seen(key, 12));
        }
        let now = Instant::now();
        s.foreground = true;
        s.chat.reading.acknowledged = Some(now);
        s.sync_reads(now);
        s.sync_reads(now + Duration::from_secs(1));
        assert!(!s.running("read-sync"));
        s.sync_reads(now + Duration::from_secs(32));
        assert!(s.running("read-sync"));
        s.cancel("read-sync");
        s.sync_reads(now + Duration::from_secs(63));
        assert!(!s.running("read-sync"));
        s.foreground = false;
        s.sync_reads(now + Duration::from_secs(200));
        assert!(!s.running("read-sync"));
    }
    #[test]
    fn live23_two_clients_coalesced_and_missed_event() {
        let mut s = state();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        s.api = Some(Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap());
        for batch in [true, false] {
            let now = Instant::now();
            if batch {
                for _ in 0..8 {
                    s.live_event(Event::Viewed(s.chat.current.clone()));
                }
                s.sync_reads(now);
                assert!(!s.running("read-sync"));
                s.sync_reads(now + Duration::from_secs(1));
            } else {
                // No socket notification. Simulate elapsed background timer.
                // Unlike the foreground, the tray must not poll read chats.
                s.foreground = false;
                s.sync_reads(now + Duration::from_secs(125));
            }
            assert!(s.running("read-sync"));
            let mut requests = 0;
            loop {
                assert!(now.elapsed() < Duration::from_secs(5));
                if let Ok((mut stream, _)) = listener.accept() {
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut buf = [0; 4096];
                    let len = stream.read(&mut buf).unwrap();
                    let req = String::from_utf8_lossy(&buf[..len]);
                    let route = if batch {
                        format!("users/me/teams/{}/channels/members", s.chat.team)
                    } else {
                        format!("channels/{}/members/{}", "b".repeat(26), s.chat.me.id)
                    };
                    assert!(req.starts_with(&format!("GET /api/v4/{route} ")));
                    let member = |key: &str, n: i64| serde_json::json!({"channel_id":key.repeat(26),"msg_count":n,"msg_count_root":n,"mention_count":0,"last_viewed_at":n*10});
                    let body = if batch {
                        serde_json::json!([member("a", 12), member("b", 11)])
                    } else {
                        member("b", 12)
                    }
                    .to_string();
                    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                    requests += 1;
                }
                if let Ok((key, _, reply)) = s.rx.try_recv() {
                    assert_eq!(key, "read-sync");
                    s.jobs.remove(key);
                    s.apply(reply.unwrap());
                    break;
                }
                std::thread::sleep(Duration::from_millis(3));
            }
            assert_eq!(requests, 1);
            assert_eq!(s.chat.unread_count(&s.chat.channels[0]), 0);
            assert_eq!(
                s.chat.unread_count(&s.chat.channels[1]),
                if batch { 1 } else { 0 }
            );
        }
        s.sync_reads(Instant::now() + Duration::from_secs(300));
        assert!(!s.running("read-sync"));
    }
    #[test]
    fn mac006_recovery_rechecks_mute_read_deletion_and_live_deduplication() {
        for mode in [
            "recover", "mute", "silent", "read", "late", "own", "deleted", "live", "revoked",
        ] {
            let mut s = state();
            s.foreground = false;
            let id = s.chat.current.clone();
            let mut p = Post {
                id: "p".repeat(26),
                channel_id: id.clone(),
                user_id: "author".into(),
                create_at: 120,
                message: "hello".into(),
                ..Default::default()
            };
            match mode {
                "mute" => {
                    s.chat.members.get_mut(&id).unwrap().notify_props =
                        serde_json::json!({"mark_unread":"mention"})
                }
                "silent" => p.props = serde_json::json!({"suppress_notifications":true}),
                "read" => s.apply_reads(s.chat.team.clone(), snapshot(&s), Ok(vec![seen("a", 12)])),
                "late" => p.create_at = 98,
                "own" => p.user_id = s.chat.me.id.clone(),
                "deleted" => p.delete_at = 124,
                "revoked" => {
                    s.chat.members.remove(&id);
                }
                "live" => s.received(&p, true),
                _ => {}
            }
            let before = s.chat.unread_count(s.chat.active().unwrap());
            s.recover_notice(100, &p);
            s.recover_notice(100, &p);
            assert_eq!(
                s.chat.extra.alerts.len(),
                usize::from(matches!(mode, "recover" | "live")),
                "{mode}"
            );
            assert_eq!(s.chat.unread_count(s.chat.active().unwrap()), before);
            if mode == "recover" {
                s.chat.extra.alerts.clear();
                s.received(&p, true);
                assert!(s.chat.extra.alerts.is_empty());
            }
        }
    }

    #[test]
    fn mac006_collapsed_thread_notices_follow_their_own_cursor() {
        let mut s = state();
        let id = s.chat.current.clone();
        let c = &mut s.chat;
        c.extra.crt = true;
        c.inline_dm = false;
        c.members.insert(id.clone(), seen("a", 12));
        c.extra.tracked.push(serde_json::from_value(serde_json::json!({
            "id":"root", "last_viewed_at":95, "last_reply_at":110, "unread_mentions":1, "unread_replies":1
        })).unwrap());
        assert!(c.notice_seen(&id, "", 110));
        assert!(!c.notice_seen(&id, "root", 110));
        assert!(c.notice_seen(&id, "root", 92));
        let p = Post {
            id: "reply".into(),
            channel_id: id.clone(),
            root_id: "root".into(),
            user_id: "author".into(),
            create_at: 110,
            ..Default::default()
        };
        s.foreground = false;
        s.received(&p, true);
        assert_eq!(s.chat.extra.alerts.len(), 1);
        s.apply(Reply::Extra(Update::ThreadRead(
            s.chat.team.clone(),
            "root".into(),
            111,
            false,
            Ok(()),
        )));
        assert!(s.chat.notice_seen(&id, "root", 110));
        assert!(!s.chat.notice_seen(&id, "root", 112));
        assert!(s.chat.extra.alerts.is_empty());
        s.chat.members.insert(id.clone(), seen("a", 9));
        assert!(!s.chat.notice_seen(&id, "", 110));
    }

    #[test]
    fn mac006_reconnect_fetches_only_new_activity_and_only_once() {
        let mut s = state();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        s.api = Some(Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap());
        s.foreground = false;
        s.chat.online = true;
        let id = s.chat.current.clone();
        let at = alerts::now();
        s.chat.channels[0].last_post_at = at - 500;
        s.remember_gap();
        s.chat.channels[0].last_post_at = at;
        s.recover_notices();
        assert!(s.running("catch-notices"));
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < Duration::from_secs(5));
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0; 4096];
                let len = stream.read(&mut buf).unwrap();
                assert!(
                    String::from_utf8_lossy(&buf[..len])
                        .starts_with(&format!("GET /api/v4/channels/{id}/posts?"))
                );
                let body=serde_json::json!({"order":["new","previous"],"posts":{
                    "new":{"id":"new","channel_id":id,"user_id":"peer","message":"new","create_at":at},
                    "previous":{"id":"previous","channel_id":id,"user_id":"peer","create_at":at-800}
                }}).to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
            if let Ok((key, _, reply)) = s.rx.try_recv() {
                assert_eq!(key, "catch-notices");
                s.jobs.remove(key);
                s.apply(reply.unwrap());
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(s.chat.extra.alerts.len(), 1);
        assert_eq!(s.chat.extra.alerts[0].1, "new");
        s.recover_notices();
        assert!(!s.running("catch-notices"));
    }

    #[test]
    fn audit_older_thread_read_removes_delivered_notice() {
        let mut s = state();
        s.chat.extra.crt = true;
        s.chat.inline_dm = false;
        let ch = s.chat.current.clone();
        let root = "r".repeat(26);
        let t=serde_json::from_value(serde_json::json!({"id":root,"last_reply_at":110,"unread_replies":1,"unread_mentions":1,"last_viewed_at":90})).unwrap();
        s.chat.extra.older_unread.push(t);
        s.chat.extra.unread_threads = 1;
        assert!(!s.chat.notice_seen(&ch, &root, 110));
        s.apply(Reply::Extra(Update::UnreadTopics(
            s.chat.team.clone(),
            vec![],
        )));
        assert_eq!(s.chat.extra.unread_threads, 0);
        assert!(
            s.chat.notice_seen(&ch, &root, 110),
            "notification still treated as unread after complete server sync"
        );
        assert!(!s.chat.notice_seen(&ch, &root, 120));
    }
    #[test]
    fn audit_thread_read_without_stored_topic() {
        let mut s = state();
        s.chat.extra.crt = true;
        s.chat.inline_dm = false;
        let ch = s.chat.current.clone();
        let root = "r".repeat(26);
        s.apply(Reply::Extra(Update::ThreadRead(
            s.chat.team.clone(),
            root.clone(),
            111,
            false,
            Ok(()),
        )));
        assert!(
            s.chat.notice_seen(&ch, &root, 110),
            "confirmed read missing when topic is not loaded"
        );
        assert!(!s.chat.notice_seen(&ch, &root, 112));
    }
    #[test]
    fn audit_unrelated_read_keeps_new_message_unread() {
        let mut s = state();
        let ch = s.chat.current.clone();
        let other = "b".repeat(26);
        let snapshot = snapshot(&s);
        s.chat.channels[0].total_msg_count += 1;
        s.chat.channels[0].last_post_at = 130;
        s.apply_reads(
            s.chat.team.clone(),
            snapshot,
            Ok(vec![seen("a", 12), seen("b", 12)]),
        );
        assert!(s.chat.notice_seen(&ch, "", 120));
        assert!(!s.chat.notice_seen(&ch, "", 130));
        assert!(s.chat.notice_seen(&other, "", 120));
        assert_eq!(s.chat.unread_count(&s.chat.channels[0]), 1);
    }
    #[test]
    fn audit_unread_topics_partial_progress_retires_only_old_notice() {
        let mut s = state();
        s.chat.extra.crt = true;
        s.chat.inline_dm = false;
        let ch = s.chat.current.clone();
        let root = "r".repeat(26);
        let t=serde_json::from_value(serde_json::json!({"id":root,"last_reply_at":130,"unread_replies":2,"last_viewed_at":90})).unwrap();
        s.chat.extra.tracked.push(t);
        s.apply(Reply::Extra(Update::ThreadRead(
            s.chat.team.clone(),
            root.clone(),
            111,
            false,
            Ok(()),
        )));
        assert!(
            s.chat.notice_seen(&ch, &root, 110),
            "read reply retained when a newer reply arrives"
        );
        assert!(!s.chat.notice_seen(&ch, &root, 130));
        assert_eq!(s.chat.extra.unread_topics().count(), 1);
    }
    #[test]
    fn audit_no_team_keeps_gap_on_reconnect() {
        let mut s = state();
        s.chat.team.clear();
        let ch = s.chat.current.clone();
        s.live_event(Event::Offline(Error::Network, 1));
        s.live_event(Event::Online);
        assert!(s.read_sync.gap.contains_key(&ch));
        s.apply(Reply::Teams(vec![]));
        assert!(
            s.read_sync.gap.contains_key(&ch),
            "lost gap before first valid channels response"
        );
    }

    #[test]
    fn audit_main_read_does_not_clear_separate_thread_or_other_chat() {
        let mut s = state();
        s.chat.extra.crt = true;
        s.chat.inline_dm = false;
        let ch = s.chat.current.clone();
        let other = "b".repeat(26);
        let root = "r".repeat(26);
        let t=serde_json::from_value(serde_json::json!({"id":root,"last_reply_at":110,"unread_replies":1,"last_viewed_at":90})).unwrap();
        s.chat.extra.tracked.push(t);
        s.apply_reads(s.chat.team.clone(), snapshot(&s), Ok(vec![seen("a", 12)]));
        assert!(s.chat.notice_seen(&ch, "", 110));
        assert!(!s.chat.notice_seen(&ch, &root, 110));
        assert!(!s.chat.notice_seen(&other, "", 110));
        assert_eq!(s.chat.extra.unread_topics().count(), 1);
    }
    #[test]
    fn audit_read_after_mute_keeps_policy_and_draft() {
        let mut s = state();
        let ch = s.chat.current.clone();
        *s.chat.drafts.text(&ch) = "local".into();
        let pending = snapshot(&s);
        s.live_event(Event::ChannelNotify(
            ch.clone(),
            serde_json::json!({"mark_unread":"mention","desktop":"none"}),
        ));
        s.apply_reads(s.chat.team.clone(), pending, Ok(vec![seen("a", 12)]));
        assert!(s.chat.notice_seen(&ch, "", 110));
        assert!(s.chat.members[&ch].muted());
        assert_eq!(s.chat.drafts.get(&ch), "local");
    }
    #[test]
    fn audit_complete_thread_snapshot_retains_newer_notice() {
        let mut s = state();
        s.chat.extra.crt = true;
        s.chat.inline_dm = false;
        let ch = s.chat.current.clone();
        let root = "r".repeat(26);
        let t=serde_json::from_value(serde_json::json!({"id":root,"last_reply_at":110,"unread_replies":1,"last_viewed_at":90})).unwrap();
        s.chat.extra.tracked.push(t);
        s.apply(Reply::Extra(Update::UnreadTopics(
            s.chat.team.clone(),
            vec![],
        )));
        assert!(s.chat.notice_seen(&ch, &root, 110));
        assert!(!s.chat.notice_seen(&ch, &root, 130));
    }
    #[test]
    fn audit_reconnect_preserves_gap_when_same_team() {
        let mut s = state();
        let ch = s.chat.current.clone();
        let t = serde_json::from_value(
            serde_json::json!({"id":s.chat.team,"name":"alpha","display_name":"Alpha","type":"O"}),
        )
        .unwrap();
        s.live_event(Event::Offline(Error::Network, 1));
        s.live_event(Event::Online);
        s.apply(Reply::Teams(vec![t]));
        assert!(s.read_sync.gap.contains_key(&ch));
    }

    #[test]
    fn audit_thread_confirmation_is_scoped_and_monotonic() {
        let mut s = state();
        s.chat.extra.crt = true;
        s.chat.inline_dm = false;
        let ch = s.chat.current.clone();
        let root = "r".repeat(26);
        let team = s.chat.team.clone();
        for (scope, unread, result) in [
            ("foreign".to_owned(), false, Ok(())),
            (team.clone(), true, Ok(())),
            (team.clone(), false, Err(Error::Network)),
        ] {
            s.apply(Reply::Extra(Update::ThreadRead(
                scope,
                root.clone(),
                111,
                unread,
                result,
            )));
            assert!(!s.chat.notice_seen(&ch, &root, 110));
        }
        for at in [111, 95] {
            s.apply(Reply::Extra(Update::ThreadRead(
                team.clone(),
                root.clone(),
                at,
                false,
                Ok(()),
            )));
            assert!(s.chat.notice_seen(&ch, &root, 110));
            assert!(!s.chat.notice_seen(&ch, &root, 111));
            assert!(!s.chat.notice_seen(&ch, "other", 110));
            assert!(!s.chat.notice_seen(&ch, "", 110));
        }
        s.live_event(Event::Offline(Error::Network, 1));
        s.live_event(Event::Online);
        assert!(s.chat.notice_seen(&ch, &root, 110));
        s.team("different".into());
        assert!(!s.chat.notice_seen(&ch, &root, 110));
        assert!(s.read_sync.gap.is_empty());
    }
    #[test]
    fn audit_older_thread_needs_valid_confirmation() {
        let mut s = state();
        s.chat.extra.crt = true;
        s.chat.inline_dm = false;
        let ch = s.chat.current.clone();
        let root = "r".repeat(26);
        let row = |last, seen| {
            serde_json::from_value(serde_json::json!({
                "id": root, "last_reply_at": last, "last_viewed_at": seen, "unread_mentions": 1
            }))
            .unwrap()
        };
        s.chat.extra.older_unread.push(row(110, 90));
        s.chat.extra.unread_threads = 1;
        s.apply(Reply::Extra(Update::UnreadTopics("other".into(), vec![])));
        s.apply(Reply::Extra(Update::Tracked(
            s.chat.team.clone(),
            None,
            Threads {
                threads: Some(vec![]),
                total: None,
                total_unread_threads: 0,
            },
        )));
        assert!(!s.chat.notice_seen(&ch, &root, 110));
        s.apply(Reply::Extra(Update::UnreadTopics(
            s.chat.team.clone(),
            vec![row(120, 111)],
        )));
        assert!(s.chat.notice_seen(&ch, &root, 110));
        assert!(!s.chat.notice_seen(&ch, &root, 120));
        s.apply(Reply::Extra(Update::UnreadTopics(
            s.chat.team.clone(),
            vec![],
        )));
        assert!(s.chat.notice_seen(&ch, &root, 120));
        assert!(!s.chat.notice_seen(&ch, &root, 121));
    }
    #[test]
    fn audit_reconnect_dm_only_recovers_after_valid_list_once() {
        let mut s = state();
        s.chat.team.clear();
        s.foreground = false;
        let ch = s.chat.current.clone();
        let at = alerts::now();
        s.chat.channels.truncate(1);
        s.chat.channels[0].last_post_at = at - 500;
        let mut updated = s.chat.channels.clone();
        updated[0].last_post_at = at;
        updated[0].last_root_post_at = at;
        let members = vec![s.chat.members[&ch].clone()];
        s.live_event(Event::Offline(Error::Network, 1));
        s.live_event(Event::Online);
        s.apply(Reply::Teams(vec![]));
        s.apply(Reply::Channels(String::new(), updated.clone(), None));
        assert_eq!(s.read_sync.gap.get(&ch), Some(&(at - 500)));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        s.api = Some(Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap());
        s.apply(Reply::Channels(
            String::new(),
            updated.clone(),
            Some(members.clone()),
        ));
        assert!(s.running("catch-notices"));
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < Duration::from_secs(5));
            if let Ok((mut stream, _)) = listener.accept() {
                stream
                    .set_read_timeout(Some(Duration::from_secs(1)))
                    .unwrap();
                let mut buf = [0; 4096];
                let len = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..len]);
                let body = if req.starts_with(&format!("GET /api/v4/channels/{ch}/posts?")) {
                    serde_json::json!({"order":["fresh"],"posts":{
                        "fresh":{"id":"fresh","channel_id":ch,"user_id":"peer","message":"fresh","create_at":at}
                    }}).to_string()
                } else {
                    String::from("{}")
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
            if let Ok(("catch-notices", _, reply)) = s.rx.try_recv() {
                s.jobs.remove("catch-notices");
                s.apply(reply.unwrap());
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(s.chat.extra.alerts.len(), 1);
        assert_eq!(s.chat.extra.alerts[0].1, "fresh");
        s.apply(Reply::Channels(String::new(), updated, Some(members)));
        assert!(!s.running("catch-notices"));
    }
}
