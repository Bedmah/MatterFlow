//! Reconcile our own unread position. Peer receipts belong to receipts.rs.
use super::*;

#[derive(Default)]
pub(super) struct ReadSync {
    front: bool,
    next: Option<Instant>,
    hint: Option<Instant>,
    throttle: Option<Instant>,
}

impl ReadSync {
    pub(super) fn invalidate(&mut self, now: Instant) {
        self.hint.get_or_insert(now + Duration::from_millis(300));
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
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Edge(i64, i64, i64, i64, Option<i64>);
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
    pub(super) fn sync_reads(&mut self, now: Instant) {
        if self.paused || self.chat.me.id.is_empty() || self.chat.channels.is_empty() {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let deadline = self.read_sync.due(now, self.foreground);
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
        let team = self.chat.team.clone();
        let me = self.chat.me.id.clone();
        let pending: HashMap<_, _> = self
            .chat
            .channels
            .iter()
            .filter(|ch| self.chat.unread_count(ch) > 0)
            .filter_map(|ch| {
                self.chat
                    .members
                    .get(&ch.id)
                    .map(|m| (ch.id.clone(), Edge::from(m)))
            })
            .collect();
        let sync = &mut self.read_sync;
        sync.hint = None;
        let interval = Duration::from_secs(if self.foreground { 30 } else { 120 });
        sync.next = Some(now + interval);
        self.ctx.request_repaint_after(interval);
        if pending.is_empty() {
            return;
        }
        sync.throttle = Some(now + Duration::from_secs(3));
        self.run("read-sync", async move {
            let result = if pending.len() == 1 || team.is_empty() {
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
            Err(e @ (Error::Expired | Error::Terms)) => {
                self.error("read-sync", e);
                return;
            }
            Err(e) => {
                let seconds = match e {
                    Error::Rate(s) => s.max(30),
                    _ => 30,
                };
                self.read_sync.throttle =
                    Some(Instant::now() + Duration::from_secs(seconds.min(3600)));
                return;
            }
        };
        let c = &mut self.chat;
        let mut changed = false;
        for m in rows {
            let id = &m.channel_id;
            let Some(before) = pending.get(id) else {
                continue;
            };
            let Some(old) = c.members.get_mut(id) else {
                continue;
            };
            // Don't overwrite a newer local read, explicit mark-unread or settings.
            // A missed "post_unread" is handled by the normal list invalidation.
            if Edge::from(&*old) != *before
                || m.last_viewed_at < old.last_viewed_at
                || m.msg_count < old.msg_count
                || m.msg_count_root < old.msg_count_root
                || m.mention_count < 0
                || m.mention_count_root.is_some_and(|n| n < 0)
                || Edge::from(&m) == *before
            {
                continue;
            }
            if m.last_viewed_at == old.last_viewed_at
                && (m.mention_count > old.mention_count
                    || m.mention_count_root.unwrap_or(0) > old.mention_count_root.unwrap_or(0))
            {
                continue;
            }
            old.msg_count = m.msg_count;
            old.msg_count_root = m.msg_count_root;
            old.mention_count = m.mention_count;
            old.mention_count_root = m.mention_count_root;
            old.last_viewed_at = m.last_viewed_at;
            changed = true;
            if c.current == *id {
                c.navigator.read_through(m.last_viewed_at, false);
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
}
