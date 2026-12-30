//! Keep drafts outside the visible chat model until /users/me/.../channels
//! has confirmed access. A role notification alone identifies no lost channel.
use super::*;
use matterflow::drafts::{Outbox, Unsent};

#[derive(Default)]
pub(super) struct Held {
    pub drafts: Drafts,
    pub outbox: HashMap<String, Pending>,
    attached: HashMap<String, Vec<Attachment>>,
}

fn parent(key: &str) -> &str {
    key.split_once(':').map_or(key, |(ch, _)| ch)
}

impl Held {
    pub fn hold(&mut self, chat: &mut Chat) {
        chat.drafts.move_matching(&mut self.drafts, |_| true);
        self.attached.extend(chat.attached.drain());
        for (k, mut p) in chat.outbox.drain() {
            if matches!(
                p.state,
                Delivery::Sending | Delivery::Retry | Delivery::Uploading
            ) {
                // A cancelled POST may have reached the server. Never retry by itself.
                p.state = Delivery::Unknown;
            }
            self.outbox.insert(k, p);
        }
    }

    pub fn allow(&mut self, chat: &mut Chat, ids: &HashSet<&String>) {
        let allowed = |key: &str| ids.iter().any(|id| id.as_str() == parent(key));
        self.drafts.move_matching(&mut chat.drafts, allowed);
        chat.outbox
            .extend(self.outbox.extract_if(|key, _| allowed(key)));
        chat.attached
            .extend(self.attached.extract_if(|key, _| allowed(key)));
    }

    pub fn remove(&mut self, channel: &str) {
        self.drafts.clear(channel);
        self.drafts.clear_threads(&format!("{channel}:"));
        self.outbox.retain(|key, _| parent(key) != channel);
        self.attached.retain(|key, _| parent(key) != channel);
    }
}

impl Pending {
    pub fn snapshot(&self) -> Unsent {
        Unsent {
            key: self.key.clone(),
            text: self.text.clone(),
            quote: self.quote.clone(),
            attachments: match self.state {
                Delivery::Reselect(n) => n,
                _ => self.file.as_ref().map_or(0, Vec::len),
            },
        }
    }

    pub fn restored(ch: &str, p: Unsent) -> Self {
        Self {
            root: ch.split_once(':').map_or("", |(_, v)| v).to_owned(),
            key: p.key,
            text: p.text,
            quote: p.quote,
            wire: String::new(),
            file: None,
            started: Instant::now(),
            state: if p.attachments == 0 {
                Delivery::Unknown
            } else {
                Delivery::Reselect(p.attachments)
            },
        }
    }
}

impl Controller {
    pub(crate) fn read_drafts(&mut self) {
        if !self.saved_ok || self.isolated {
            return;
        }
        let Some(api) = &self.api else { return };
        let result = matterflow::drafts::load_pending(self.slot, &api.base, &self.chat.me.id);
        self.draft_conflict = false;
        self.drafts_unreadable = match result {
            Err(_) => true,
            Ok(None) => false,
            Ok(Some((drafts, pending))) => !self.merge_drafts(drafts, pending),
        };
    }

    fn merge_drafts(&mut self, drafts: Drafts, pending: Outbox) -> bool {
        // Retry may happen after typing. Never replace either version of a
        // conflicting conversation or expose data before membership is known.
        let occupied = |ch: &String| {
            self.chat.drafts.has(ch) || self.held.drafts.has(ch)
                || self.chat.attached.contains_key(ch) || self.held.attached.contains_key(ch)
                || self.chat.outbox.contains_key(ch) || self.held.outbox.contains_key(ch)
        };
        if drafts.entries().map(|(ch, _)| ch).chain(drafts.1.keys())
            .chain(drafts.2.keys()).chain(pending.keys()).any(occupied)
        {
            self.draft_conflict = true;
            return false;
        }
        self.snapshot = (drafts.clone(), pending.clone());
        let mut recovered = Held::default();
        recovered.drafts = drafts;
        for (ch, p) in pending {
            let restored = Pending::restored(&ch,p);
            recovered.outbox.insert(ch,restored);
        }
        let channels = self.chat.channels.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        recovered.allow(&mut self.chat, &channels.iter().collect());
        recovered.drafts.move_matching(&mut self.held.drafts, |_| true);
        self.held.outbox.extend(recovered.outbox);
        true
    }

    fn draft_file_counts(&self) -> HashMap<String, usize> {
        let mut counts = self.held.drafts.2.clone();
        counts.extend(self.chat.drafts.2.iter().map(|(ch, n)| (ch.clone(), *n)));
        for (ch, files) in self.chat.attached.iter().chain(&self.held.attached) {
            if !files.is_empty() {
                // Imported server drafts may come from a server with a higher
                // limit. Never write a count this client cannot reselect.
                let count = counts.entry(ch.clone()).or_default();
                *count = count.saturating_add(files.len()).min(10);
            }
        }
        counts
    }

    pub(crate) fn store_drafts(&mut self) {
        if !self.saved_ok || self.isolated {
            return;
        }
        let Some(api) = &self.api else { return };
        let pending: Outbox = self
            .held
            .outbox
            .iter()
            .chain(&self.chat.outbox)
            .map(|(ch, p)| (ch.clone(), p.snapshot()))
            .collect();
        let visible = &self.chat.drafts;
        let held = &self.held.drafts;
        let last = &self.snapshot.0;
        let counts = self.draft_file_counts();
        if self.snapshot.1 == pending
            && last.2 == counts
            && last.1.len() == visible.1.len() + held.1.len()
            && visible
                .1
                .iter()
                .chain(&held.1)
                .all(|(k, v)| last.1.get(k) == Some(v))
            && visible
                .entries()
                .chain(held.entries())
                .all(|(k, v)| last.get(k) == v)
            && last
                .entries()
                .all(|(k, v)| visible.get(k) == v || held.get(k) == v)
        {
            self.draft_error = false;
            return;
        }
        if self.drafts_unreadable {
            self.draft_error = true;
            return;
        }
        let mut drafts = held.clone();
        visible.clone().move_matching(&mut drafts, |_| true);
        drafts.2 = counts;
        self.draft_error = matterflow::drafts::save_pending(
            self.slot,
            &api.base,
            &self.chat.me.id,
            &drafts,
            &pending,
        )
        .is_none();
        if self.draft_error {
            self.snapshot_at = Instant::now() + Duration::from_secs(5);
        } else {
            self.snapshot = (drafts, pending);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pending(n: usize) -> Pending {
        Pending::restored(
            "a:x",
            Unsent {
                key: "msg".into(),
                text: String::new(),
                quote: None,
                attachments: n,
            },
        )
    }

    #[test]
    fn unreadable_drafts_cannot_be_replaced_and_retry_merges_only_free_slots() {
        let mut c = Controller::new(egui::Context::default(), false);
        c.chat.channels.push(Channel { id: "room".into(), ..Default::default() });
        *c.chat.drafts.text("other") = "new".into();
        let mut disk = Drafts::default();
        *disk.text("room") = "old".into();
        disk.2.insert("hidden:thread".into(), 1);
        *c.chat.drafts.text("room") = "conflicting".into();
        assert!(!c.merge_drafts(disk.clone(), Outbox::new()));
        assert!(c.draft_conflict);
        assert_eq!(c.chat.drafts.get("room"), "conflicting");
        assert!(!c.held.drafts.has("hidden:thread"));
        c.chat.drafts.clear("room");
        assert!(c.merge_drafts(disk, Outbox::new()));
        assert_eq!(c.chat.drafts.get("other"), "new");
        assert_eq!(c.chat.drafts.get("room"), "old");
        assert!(!c.chat.drafts.has("hidden:thread"));
        assert_eq!(c.held.drafts.2["hidden:thread"], 1);
    }

    #[test]
    fn reselected_files_survive_partial_reselection_and_guard_the_send_button() {
        let mut c = Controller::new(egui::Context::default(), false);
        c.chat.current = "a".into();
        c.chat.drafts.2.insert("a".into(), 2);
        *c.chat.drafts.text("a") = "with files".into();
        c.chat.plan(true, String::new(), "a".into());
        assert!(c.chat.desk.dialog.is_none());
        let path = std::env::current_exe().unwrap();
        c.attach_to("a".into(), path.clone());
        c.attach_to("a".into(), path);
        assert_eq!(c.chat.drafts.2["a"], 1);
        assert_eq!(c.draft_file_counts()["a"], 2);
        c.held.hold(&mut c.chat);
        assert_eq!(c.draft_file_counts()["a"], 2);
        c.held.allow(&mut c.chat, &HashSet::from([&String::from("a")]));
        c.apply(Reply::Extra(Update::Clipboard(vec![0], "a".into())));
        assert!(!c.chat.drafts.2.contains_key("a"));
        assert_eq!(c.draft_file_counts()["a"], 2);
        for _ in 0..10 {
            c.apply(Reply::Extra(Update::Clipboard(vec![0], "a".into())));
        }
        assert_eq!(c.draft_file_counts()["a"], 10);
        c.chat.drafts.2.insert("a".into(), 1);
        assert_eq!(c.draft_file_counts()["a"], 10);
    }

    #[test]
    fn download_success_clears_only_the_download_error() {
        let mut c = Controller::new(egui::Context::default(), false);
        c.error = Some(Error::Forbidden);
        c.chat.history_error = Some(Error::Server(503));
        c.error("download", Error::Protocol);
        assert_eq!(c.chat.download_error, Some(Error::Protocol));
        let record = matterflow::downloads::Record::new(
            "saved".into(), std::env::current_exe().unwrap()).unwrap();
        c.apply(Reply::Saved(Some(record)));
        assert!(c.chat.download_error.is_none());
        assert_eq!(c.error, Some(Error::Forbidden));
        assert_eq!(c.chat.history_error, Some(Error::Server(503)));
    }

    #[test]
    fn hidden_until_confirmed_and_scoped_by_parent() {
        let mut chat = Chat::default();
        *chat.drafts.text("a") = "one".into();
        *chat.drafts.text("a:x") = "two".into();
        *chat.drafts.text("aa:x") = "secret".into();
        chat.drafts.1.insert("a:x".into(), "reply".into());
        let mut p = pending(0);
        p.state = Delivery::Sending;
        chat.outbox.insert("a:x".into(), p);
        let mut held = Held::default();
        held.hold(&mut chat);
        held.hold(&mut chat);
        assert!(chat.outbox.is_empty() && !chat.drafts.has("a"));
        let a = String::from("a");
        held.allow(&mut chat, &HashSet::from([&a]));
        assert_eq!(chat.drafts.get("a"), "one");
        assert_eq!(chat.drafts.get("a:x"), "two");
        assert_eq!(chat.drafts.1["a:x"], "reply");
        assert!(matches!(chat.outbox["a:x"].state, Delivery::Unknown));
        assert!(!chat.drafts.has("aa:x"));
        held.remove("aa");
        assert!(!held.drafts.has("aa:x"));
    }

    #[test]
    fn partial_upload_keeps_acknowledged_id_and_ignores_stale_picker() {
        let mut c = Controller::new(egui::Context::default(), false);
        c.chat.current = "a".into();
        let file = |id| Attachment {
            stamp: None,
            _lease: None,
            id,
            path: "Clipboard.png".into(),
            image: Some(std::sync::Arc::new(vec![1])),
            uploaded: None,
        };
        let mut p = pending(0);
        p.state = Delivery::Uploading;
        p.file = Some(vec![file(1), file(2)]);
        c.chat.outbox.insert("a".into(), p);
        c.apply(Reply::Uploaded(
            "a".into(),
            "msg".into(),
            vec!["accepted".into()],
            Err(Error::Server(503)),
        ));
        let p = &c.chat.outbox["a"];
        assert!(p.state == Delivery::Failed(Error::Server(503)));
        let files = p.file.as_ref().unwrap();
        assert_eq!(files[0].uploaded.as_deref(), Some("accepted"));
        assert!(files[1].uploaded.is_none());
        let next = Pending::restored("a", p.snapshot());
        c.chat.outbox.insert("a".into(), next);
        c.apply(Reply::Reselected(
            "a".into(),
            "stale".into(),
            vec![file(3), file(4)],
        ));
        assert!(c.chat.attached.is_empty());
        c.apply(Reply::Reselected(
            "a".into(),
            "msg".into(),
            vec![file(5), file(6)],
        ));
        assert!(c.chat.outbox.is_empty());
        assert_eq!(c.chat.attached["a"].len(), 2);
        assert!(!c.running("send"));
    }

    #[test]
    fn file_only_queue_survives_two_restarts_without_replaying() {
        let p = pending(2);
        let restored = Pending::restored("a:x", p.snapshot());
        assert_eq!(restored.root, "x");
        assert!(restored.file.is_none());
        assert!(matches!(restored.state, Delivery::Reselect(2)));
        assert_eq!(restored.snapshot().attachments, 2);
    }
}
