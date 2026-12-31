//! Keep drafts outside the visible chat model until /users/me/.../channels
//! has confirmed access. A role notification alone identifies no lost channel.
use super::*;
use matterflow::drafts::{Outbox, Unsent};

use matterflow::drafts::Snapshot;

impl Chat {
    pub(super) fn draft_snapshot(&self) -> Snapshot {
        let mut drafts = self.local_drafts();
        let mut pending: Outbox = self
            .outbox
            .iter()
            .map(|(k, p)| (k.clone(), p.snapshot()))
            .collect();
        let mut count = |key: &String, files: &[Attachment]| {
            if !files.is_empty() {
                let n = drafts.2.entry(key.clone()).or_default();
                *n = n.saturating_add(files.len()).min(10);
            }
        };
        for (k, v) in &self.attached {
            count(k, v);
        }
        for (key, held) in &self.held_drafts {
            if self.occupied(key) {
                continue;
            }
            if let Some(files) = &held.files {
                count(key, files);
            }
            if let Some(p) = &held.pending {
                pending.insert(key.clone(), p.snapshot());
            }
        }
        Snapshot {
            drafts,
            pending,
            teams: self.work_scope(),
        }
    }

    pub(super) fn restore_drafts(&mut self, data: Snapshot) {
        self.work_teams.extend(data.teams);
        let mut loaded = Chat {
            drafts: data.drafts,
            ..Default::default()
        };
        for (ch, p) in data.pending {
            let item = Pending::restored(&ch, p);
            loaded.outbox.insert(ch, item);
        }
        loaded.hold_drafts(None);
        for (key, mut held) in loaded.held_drafts {
            held.team = self
                .work_teams
                .get(key.split(':').next().unwrap_or_default())
                .cloned();
            self.held_drafts.insert(key, held);
        }
        // No list yet at login. In particular, an empty team ID is also the
        // legitimate owner of direct messages, not evidence of revocation.
        if self.channels.is_empty() {
            return;
        }
        let listed = self
            .channels
            .iter()
            .map(|ch| ch.id.clone())
            .collect::<Vec<_>>();
        self.restore_confirmed_drafts(
            &listed.iter().map(String::as_str).collect(),
            &self.members.keys().cloned().collect(),
        );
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
                _ => self.file.as_ref().map_or(0, |f| f.len().clamp(1, 10)),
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
                Delivery::Recovered(false)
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
        let result = matterflow::drafts::load_scoped(self.slot, &api.base, &self.chat.me.id);
        self.draft_conflict = false;
        self.drafts_unreadable = match result {
            Err(_) => true,
            Ok(None) => false,
            Ok(Some(data)) => !self.merge_snapshot(data),
        };
    }

    #[cfg(test)]
    fn merge_drafts(&mut self, drafts: Drafts, pending: Outbox) -> bool {
        self.merge_snapshot(Snapshot {
            drafts,
            pending,
            ..Default::default()
        })
    }

    fn merge_snapshot(&mut self, data: Snapshot) -> bool {
        let drafts = &data.drafts;
        let pending = &data.pending;
        // Retry may happen after typing. Never replace either version of a
        // conflicting conversation or expose data before membership is known.
        let occupied =
            |ch: &String| self.chat.occupied(ch) || self.chat.held_drafts.contains_key(ch);
        if drafts
            .entries()
            .map(|(ch, _)| ch)
            .chain(drafts.1.keys())
            .chain(drafts.2.keys())
            .chain(pending.keys())
            .any(occupied)
        {
            self.draft_conflict = true;
            return false;
        }
        self.snapshot = data.clone();
        self.chat.restore_drafts(data);
        true
    }

    #[cfg(test)]
    fn draft_file_counts(&self) -> HashMap<String, usize> {
        self.chat.draft_snapshot().drafts.2
    }

    pub(crate) fn store_drafts(&mut self) {
        if !self.saved_ok || self.isolated {
            return;
        }
        let Some(api) = &self.api else { return };
        let data = self.chat.draft_snapshot();
        if self.snapshot == data {
            self.draft_error = false;
            return;
        }
        if self.drafts_unreadable {
            self.draft_error = true;
            return;
        }
        self.draft_error = matterflow::drafts::save_scoped(
            self.slot,
            &api.base,
            &self.chat.me.id,
            &data.drafts,
            &data.pending,
            &data.teams,
        )
        .is_none();
        if self.draft_error {
            self.snapshot_at = Instant::now() + Duration::from_secs(5);
        } else {
            self.snapshot = data;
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
        c.chat.channels.push(Channel {
            id: "room".into(),
            ..Default::default()
        });
        *c.chat.drafts.text("other") = "new".into();
        let mut disk = Drafts::default();
        *disk.text("room") = "old".into();
        disk.2.insert("hidden:thread".into(), 1);
        *c.chat.drafts.text("room") = "conflicting".into();
        assert!(!c.merge_drafts(disk.clone(), Outbox::new()));
        assert!(c.draft_conflict);
        assert_eq!(c.chat.drafts.get("room"), "conflicting");
        assert!(!c.chat.local_drafts().has("hidden:thread"));
        c.chat.drafts.clear("room");
        assert!(c.merge_drafts(disk, Outbox::new()));
        assert_eq!(c.chat.drafts.get("other"), "new");
        assert_eq!(c.chat.drafts.get("room"), "old");
        assert!(!c.chat.drafts.has("hidden:thread"));
        assert_eq!(c.chat.local_drafts().2["hidden:thread"], 1);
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
        c.chat.hold_drafts(None);
        assert_eq!(c.draft_file_counts()["a"], 2);
        c.chat
            .restore_confirmed_drafts(&HashSet::from(["a"]), &HashSet::new());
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
        let record =
            matterflow::downloads::Record::new("saved".into(), std::env::current_exe().unwrap())
                .unwrap();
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
        chat.hold_drafts(None);
        chat.hold_drafts(None);
        assert!(chat.outbox.is_empty() && !chat.drafts.has("a"));
        chat.restore_confirmed_drafts(&HashSet::from(["a"]), &HashSet::new());
        assert_eq!(chat.drafts.get("a"), "one");
        assert_eq!(chat.drafts.get("a:x"), "two");
        assert_eq!(chat.drafts.1["a:x"], "reply");
        assert!(matches!(chat.outbox["a:x"].state, Delivery::Unknown));
        assert!(!chat.drafts.has("aa:x"));
        chat.purge_work("aa");
        assert!(!chat.local_drafts().has("aa:x"));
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
    fn teamless_direct_draft_survives_startup_before_channel_list() {
        let mut c = Chat::default();
        c.channels.push(Channel {
            id: "dm".into(),
            kind: "D".into(),
            ..Default::default()
        });
        *c.drafts.text("dm") = "private".into();
        let data = c.draft_snapshot();
        assert_eq!(data.teams["dm"], "");
        let mut restored = Chat::default();
        restored.restore_drafts(data);
        assert!(!restored.drafts.has("dm"));
        assert_eq!(restored.local_drafts().get("dm"), "private");
        restored.restore_confirmed_drafts(&HashSet::from(["dm"]), &HashSet::new());
        assert_eq!(restored.drafts.get("dm"), "private");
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
