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
                    let mut posts = a.channel_page(&ch, None, false).await?;
                    let mut previous = String::new();
                    while posts.len() < LIMIT
                        && posts.len() >= PAGE
                        && posts.first().is_some_and(|p| p.create_at > from)
                    {
                        let before = posts[0].id.clone();
                        if before == previous {
                            break;
                        }
                        previous = before.clone();
                        let mut earlier = a.channel_page(&ch, Some(&before), false).await?;
                        let full = earlier.len() >= PAGE;
                        earlier.append(&mut posts);
                        posts = earlier;
                        if !full {
                            break;
                        }
                    }
                    Ok(Reply::Page(ch, false, posts))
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
