//! Local presentation of direct messages. Never modify the server's thread preference.
use super::*;

pub fn scope(base: &str, user: &str) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        Sha256::digest(format!("matterflow/dm/v1/{base}\0{user}"))
    )
}
impl Chat {
    pub fn peer_dialog(&self, ch: &Channel) -> bool {
        ch.kind == "D"
            && ch
                .peer(&self.me.id)
                .is_some_and(|v| !v.is_empty() && v != self.me.id)
    }
    pub fn inline_channel(&self, ch: &Channel) -> bool {
        self.inline_dm && self.peer_dialog(ch)
    }
    pub fn inline(&self, ch: &str) -> bool {
        self.inline_dm
            && self
                .channels
                .iter()
                .any(|c| c.id == ch && self.peer_dialog(c))
    }
    pub fn collapsed(&self, ch: &Channel) -> bool {
        self.extra.crt && !self.inline_channel(ch)
    }
    #[cfg(test)]
    pub fn thread_unread(&self) -> i64 {
        let hidden: i64 = self
            .extra
            .tracked
            .iter()
            .filter(|v| {
                v.unread_replies > 0 && v.post.as_ref().is_some_and(|p| self.inline(&p.channel_id))
            })
            .count() as i64;
        (self.extra.unread_threads - hidden).max(0)
    }
}
impl Controller {
    pub fn park_thread(&mut self) {
        if let Panel::Thread(id) = &self.chat.panel
            && self.chat.active().is_some()
        {
            self.chat.parked_threads.insert(
                self.chat.current.clone(),
                (id.clone(), self.chat.thread_ui.detached),
            );
        }
    }
    pub fn leave_preferences(&mut self) {
        self.dismiss();
        if !self.chat.inline(&self.chat.current)
            && let Some((id, detached)) = self.chat.parked_threads.remove(&self.chat.current)
        {
            self.thread(id);
            self.chat.thread_ui.detached = detached;
        }
    }
    pub fn set_inline_dm(&mut self, on: bool) {
        if self.chat.inline_dm == on {
            return;
        }
        self.chat.inline_dm = on;
        let ids = self
            .chat
            .channels
            .iter()
            .filter(|ch| self.chat.peer_dialog(ch))
            .map(|ch| ch.id.clone())
            .collect::<HashSet<_>>();
        self.chat.extra.cache.retain(|ch, _| !ids.contains(ch));
        // DM previews include replies in both layouts. Only the timeline changes.
        if !ids.contains(&self.chat.current) {
            return;
        }
        self.park_thread();
        if matches!(self.chat.panel, Panel::Thread(_)) {
            self.dismiss()
        }
        self.cancel("restorepoint");
        self.cancel("page");
        self.cancel("jump");
        let c = &mut self.chat;
        let mut anchor = c.last_visible.clone();
        let collapsed = !on;
        if collapsed {
            if let Some((id, y)) = &mut anchor
                && let Some(p) = c.feed.posts.iter().find(|p| p.id == *id)
                && !p.root_id.is_empty()
            {
                *id = p.root_id.clone();
                *y = 0.;
            }
            c.feed.posts.retain(|p| p.root_id.is_empty());
        }
        c.feed.version += 1;
        c.anchor = anchor.clone();
        c.just_opened = false;
        c.extra.jump = None;
        c.guard_read = true;
        c.loading = false;
        if let Some((id, y)) = anchor
            && (c.extra.context || !c.feed.posts.iter().rev().take(PAGE).any(|p| p.id == id))
            && let Some(api) = self.api.clone()
        {
            // Refill around the visible row, even when it is far outside the latest page.
            self.run("restorepoint", async move {
                let (channel, mut posts) = api.around_mode(&id, !collapsed).await?;
                if collapsed {
                    posts.posts.retain(|p| p.root_id.is_empty())
                }
                Ok(Reply::Work(WorkReply::History(channel, posts, id, y)))
            })
        }
        if !self.chat.extra.context {
            if on
                && let Some(a) = self.api.clone()
                && let Some(oldest) = self.chat.feed.posts.first()
            {
                // Refill the loaded interval in pages, including replies between the old roots.
                let from = oldest.create_at;
                let ch = self.chat.current.clone();
                self.chat.loading = true;
                self.run("page", async move {
                    let mut window = a.window_page(&ch, None, false, false).await?;
                    while window.posts.len() < LIMIT
                        && window.posts.first().is_some_and(|p| p.create_at > from)
                    {
                        let Some(before) = window.before.as_deref() else {
                            break;
                        };
                        let mut earlier = a.window_page(&ch, Some(before), false, false).await?;
                        if earlier.posts.is_empty() {
                            break;
                        }
                        earlier.posts.append(&mut window.posts);
                        window = earlier;
                    }
                    Ok(Reply::RawPage(ch, window))
                });
            } else {
                self.page(false);
            }
        }
    }
    pub fn set_reminder(&mut self, post: String, ms: i64) {
        if self.running("reminder") {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let uid = self.chat.me.id.clone();
        self.error = None;
        self.run("reminder", async move {
            api.remind(&uid, &post, ms.div_euclid(1000)).await?;
            Ok(Reply::Reminder)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_non_direct_thread_when_changing_dm_mode() {
        let mut s = Controller::new(egui::Context::default(), false);
        s.isolated = true;
        s.chat.me.id = "me".into();
        s.chat.extra.crt = true;
        for kind in ["G", "O", "P"] {
            let ch = Channel {
                id: kind.into(),
                kind: kind.into(),
                name: "me__other".into(),
                ..Default::default()
            };
            s.chat.channels.push(ch);
            s.chat.current = kind.into();
            s.chat.panel = Panel::Thread("root".into());
            s.chat.thread_ui.detached = true;
            for on in [true, false] {
                s.collection(Panel::Settings);
                s.set_inline_dm(on);
                s.leave_preferences();
                assert!(
                    matches!(&s.chat.panel,Panel::Thread(v) if v=="root"),
                    "lost {kind}"
                );
                assert!(s.chat.thread_ui.detached);
                assert!(!s.chat.inline(kind));
            }
        }
    }
    #[test]
    fn direct_mode_roundtrip() {
        let mut s = Controller::new(egui::Context::default(), false);
        s.isolated = true;
        s.foreground = false;
        s.chat.me.id = "me".into();
        s.chat.extra.crt = true;
        for (id, kind, name) in [
            ("dm", "D", "me__other"),
            ("notes", "D", "me__me"),
            ("group", "G", "me__other"),
            ("room", "O", "room"),
            ("private", "P", "room"),
        ] {
            s.chat.channels.push(Channel {
                id: id.into(),
                kind: kind.into(),
                name: name.into(),
                ..Default::default()
            });
        }
        assert_ne!(
            scope("https://a.example", "me"),
            scope("https://b.example", "me")
        );
        assert_ne!(
            scope("https://a.example", "me"),
            scope("https://a.example", "other")
        );
        s.chat.current = "dm".into();
        s.chat.panel = Panel::Thread("old".into());
        s.chat.thread_ui.detached = true;
        *s.chat.drafts.text("dm") = "main".into();
        *s.chat.drafts.text("dm:old") = "separate".into();
        s.chat.drafts.1.insert("dm:old".into(), "child".into());
        let mut p = Post {
            channel_id: "dm".into(),
            id: "child".into(),
            user_id: "other".into(),
            root_id: "old".into(),
            create_at: 321,
            message: "body".into(),
            ..Default::default()
        };
        s.merge(p.clone());
        assert!(s.chat.feed.posts.is_empty());
        s.collection(Panel::Settings);
        s.set_inline_dm(true);
        s.leave_preferences();
        assert!(s.chat.guard_read && matches!(s.chat.panel, Panel::Closed));
        for ch in &s.chat.channels {
            assert_eq!(s.chat.collapsed(ch), ch.id != "dm");
        }
        for _ in 0..2 {
            s.live_event(Event::Post(Box::new(p.clone()), true));
        }
        assert_eq!(s.chat.feed.posts.len(), 1);
        assert_eq!(s.chat.extra.alerts.len(), 1);
        p.message = "edited".into();
        p.update_at = 444;
        s.live_event(Event::Post(Box::new(p.clone()), false));
        assert_eq!(s.chat.feed.posts[0].message, "edited");
        assert_eq!(s.chat.channels[0].total_msg_count, 1);
        s.collection(Panel::Settings);
        s.set_inline_dm(false);
        s.leave_preferences();
        assert!(matches!(s.chat.panel,Panel::Thread(ref v) if v=="old"));
        assert!(s.chat.thread_ui.detached && s.chat.feed.posts.is_empty());
        assert_eq!(s.chat.drafts.get("dm"), "main");
        assert_eq!(s.chat.drafts.get("dm:old"), "separate");
        assert_eq!(s.chat.drafts.1["dm:old"], "child");
        s.set_inline_dm(true);
        s.merge(p.clone());
        s.live_event(Event::Deleted("dm".into(), p.id));
        assert!(s.chat.feed.posts.is_empty());
    }
    #[test]
    fn tomorrow_local_time() {
        let user = User {
            timezone: serde_json::json!({"useAutomaticTimezone":"false","manualTimezone":"Asia/Tokyo"}),
            ..Default::default()
        };
        let zone = planner::reminder_zone(&user);
        assert_eq!(
            planner::parse_in("01.01.2027", "09:00", &zone),
            Some(
                "2027-01-01T00:00:00Z"
                    .parse::<jiff::Timestamp>()
                    .unwrap()
                    .as_millisecond()
            )
        );
        let start = planner::parse("31.12.2026", "23:58").unwrap();
        let tomorrow = planner::tomorrow_at_nine(start, &jiff::tz::TimeZone::system()).unwrap();
        assert_eq!(planner::parse("01.01.2027", "09:00"), Some(tomorrow));
    }
}

// Store only salted channel fingerprints, separately from preferences and drafts.
// A damaged or missing hint must never prevent loading an account.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Recent(Vec<(String, String)>);
impl Recent {
    fn load(path: &std::path::Path) -> Self {
        let read = || {
            let meta = path.symlink_metadata().ok()?;
            if !meta.is_file() || meta.len() > 64 * 1024 {
                return None;
            }
            serde_json::from_slice(&std::fs::read(path).ok()?).ok()
        };
        read().unwrap_or_default()
    }

    fn save(mut self, path: &std::path::Path, team: String, channel: &str) -> std::io::Result<()> {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let digest = scope(&team, channel);
        if self.0.iter().any(|(t, c)| t == &team && c == &digest) {
            return Ok(());
        }
        self.0.retain(|(t, _)| t != &team);
        self.0.insert(0, (team, digest));
        self.0.truncate(128);
        let tmp = path.with_extension(format!("{}.tmp", rand::random::<u64>()));
        let mut f = std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&tmp)?;
        let result = f.write_all(&serde_json::to_vec(&self)?).and_then(|_| std::fs::rename(&tmp, path));
        if result.is_err() {
            let _ = std::fs::remove_file(tmp);
        }
        result
    }
}

impl Controller {
    fn recent_path(&self) -> Option<std::path::PathBuf> {
        if self.isolated || !self.saved_ok || self.chat.dm_scope.is_empty() || self.chat.team.is_empty() {
            return None;
        }
        Some(matterflow::updates::local().ok()?.join(format!("recent-{}.dat", self.slot)))
    }

    pub(super) fn remember_chat(&self) {
        if !self.chat.current.is_empty() && self.chat.active().is_some()
            && let Some(path) = self.recent_path()
        {
            let _ = Recent::load(&path).save(&path, scope(&self.chat.dm_scope, &self.chat.team), &self.chat.current);
        }
    }

    pub(super) fn initial_chat(&self) -> Option<&Channel> {
        let recent = self.recent_path().map(|p| Recent::load(&p)).unwrap_or_default();
        self.chat.initial_chat(&recent)
    }
}

impl Chat {
    fn initial_chat(&self, recent: &Recent) -> Option<&Channel> {
        let key = scope(&self.dm_scope, &self.team);
        let saved = recent.0.iter().find(|(t, _)| t == &key);
        let mut first = None;
        for ch in &self.channels {
            if ch.delete_at != 0 || ch.id.is_empty() || (!ch.team_id.is_empty() && ch.team_id != self.team) {
                continue;
            }
            // Opening hidden conversations would also change a server preference.
            if ch.peer(&self.me.id).is_some_and(|peer| self.extra.pref("direct_channel_show", peer) == Some("false"))
                || ch.kind == "G" && self.extra.pref("group_channel_show", &ch.id) == Some("false")
            {
                continue;
            }
            first.get_or_insert(ch);
            if saved.is_none_or(|(_, id)| &scope(&key, &ch.id) == id) {
                return Some(ch);
            }
        }
        first
    }
}

#[test]
fn recent_chat_is_scoped_and_falls_back_to_available_channels() {
    let path = std::env::temp_dir().join(format!("mf-recent-{}", rand::random::<u64>()));
    let mut chat = Chat::default();
    chat.dm_scope = scope("https://example.test", "alice");
    chat.team = "team".into();
    chat.channels = ["first", "private-id"].map(|id| Channel { id: id.into(), ..Default::default() }).into();
    Recent::default().save(&path, scope(&chat.dm_scope, &chat.team), "private-id").unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("private-id"));
    let data = Recent::load(&path);
    assert_eq!(chat.initial_chat(&data).unwrap().id, "private-id");
    chat.team = "other".into();
    assert_eq!(chat.initial_chat(&data).unwrap().id, "first");
    chat.team = "team".into();
    let alice = std::mem::replace(&mut chat.dm_scope, scope("https://example.test", "bob"));
    assert_eq!(chat.initial_chat(&data).unwrap().id, "first");
    chat.dm_scope = alice;
    chat.channels[1].delete_at = 1;
    assert_eq!(chat.initial_chat(&data).unwrap().id, "first");
    chat.channels[1].delete_at = 0;
    std::fs::write(&path, b"incomplete").unwrap();
    assert_eq!(chat.initial_chat(&Recent::load(&path)).unwrap().id, "first");
    std::fs::remove_file(path).unwrap();
}
