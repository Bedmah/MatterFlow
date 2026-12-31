//! End-to-end state changes for unsent work. Never touch a saved account.
use super::*;

fn state() -> Controller {
    let mut s = Controller::new(egui::Context::default(), false);
    s.chat.me.id = "me".into();
    s.chat.team = "first".into();
    for id in ["main", "other"] {
        s.chat.channels.push(Channel {
            id: id.into(),
            team_id: "first".into(),
            kind: "O".into(),
            ..Default::default()
        });
        s.chat.members.insert(
            id.into(),
            Membership {
                channel_id: id.into(),
                ..Default::default()
            },
        );
    }
    s.chat.current = "main".into();
    *s.chat.drafts.text("other:root") = "reply".into();
    s
}
fn item(id: u64) -> Attachment {
    Attachment {
        _lease: None,
        stamp: None,
        image: None,
        id,
        uploaded: None,
        path: "not-persisted.txt".into(),
    }
}
fn attempt() -> Pending {
    Pending {
        quote: None,
        text: "caption".into(),
        wire: "caption".into(),
        key: "attempt".into(),
        started: Instant::now(),
        state: Delivery::Uploading,
        root: String::new(),
        file: Some(vec![item(1), item(2)]),
    }
}
fn list(s: &mut Controller, keep: bool, complete: bool) {
    let mut channels = s.chat.channels.clone();
    if !keep {
        channels.retain(|c| c.id != "other");
    }
    let members = complete.then(|| {
        channels
            .iter()
            .map(|c| Membership {
                channel_id: c.id.clone(),
                ..Default::default()
            })
            .collect()
    });
    s.apply(Reply::Channels("first".into(), channels, members));
}
#[test]
fn drafts27_policy_is_not_proof_of_removal() {
    let mut s = state();
    let channels = s.chat.channels.clone();
    s.chat.attached.insert("other".into(), vec![item(0)]);
    s.chat.outbox.insert("main".into(), attempt());
    s.run("send", std::future::pending());
    s.live_event(Event::Revoked);
    assert!(!s.running("send") && !s.delivery_busy());
    assert!(s.chat.channels.is_empty() && s.chat.current.is_empty());
    let members = channels
        .iter()
        .map(|c| Membership {
            channel_id: c.id.clone(),
            ..Default::default()
        })
        .collect();
    s.apply(Reply::Channels("first".into(), channels, Some(members)));
    assert_eq!(s.chat.drafts.get("other:root"), "reply");
    assert_eq!(s.chat.attached["other"].len(), 1);
    assert_eq!(s.chat.outbox["main"].text, "caption");
}
#[test]
fn drafts27_ambiguous_then_definitive_and_restart() {
    for restart in [false, true] {
        let mut s = state();
        s.chat.outbox.insert("other".into(), attempt());
        list(&mut s, false, false);
        assert!(!s.chat.drafts.has("other:root") && !s.delivery_busy());
        assert_eq!(s.chat.local_drafts().get("other:root"), "reply");
        assert_eq!(s.chat.draft_snapshot().pending["other"].text, "caption");
        if restart {
            let data = s.chat.draft_snapshot();
            s = state();
            s.chat.channels.retain(|c| c.id == "main");
            s.chat.restore_drafts(data);
        }
        list(&mut s, false, true);
        assert!(!s.chat.local_drafts().has("other:root"));
        assert!(s.chat.outbox.is_empty() && s.suspend_native());
    }
}
#[test]
fn drafts27_ambiguous_direct_and_group_without_team() {
    for kind in ["D", "G"] {
        let mut s = state();
        let other = &mut s.chat.channels[1];
        other.kind = kind.into();
        other.team_id.clear();
        list(&mut s, false, false);
        assert_eq!(s.chat.local_drafts().get("other:root"), "reply");
        list(&mut s, false, true);
        assert!(!s.chat.local_drafts().has("other:root"));
    }
}
#[test]
fn drafts27_planner_cancel_only_for_matching_channel() {
    let mut s = state();
    s.chat.desk.dialog = Some(Plan::change(
        WorkingPost {
            channel_id: "main".into(),
            ..Default::default()
        },
        true,
        Operation::Save,
    ));
    s.run("worksave", std::future::pending());
    s.live_event(Event::Removed("other".into()));
    assert!(s.running("worksave"));
    s.live_event(Event::Removed("main".into()));
    assert!(!s.running("worksave"));
}
#[test]
fn drafts27_leave_prior_team_only() {
    let mut s = state();
    s.team("second".into());
    *s.chat.drafts.text("current-team") = "keep".into();
    s.live_event(Event::TeamRemoved("first".into()));
    assert!(!s.chat.local_drafts().has("other:root"));
    assert_eq!(s.chat.drafts.get("current-team"), "keep");
}
#[test]
fn drafts27_ordinary_attachment_warning_is_not_a_post() {
    let mut s = state();
    s.chat.attached.insert("main".into(), vec![item(1)]);
    let data = s.chat.draft_snapshot();
    let json = serde_json::to_string(&data).unwrap();
    assert!(!json.contains("not-persisted"));
    let mut other = state();
    other.chat.restore_drafts(data);
    other.chat.confirm("main", "", &Post::default());
    assert!(!other.chat.outbox.contains_key("main"));
    assert_eq!(other.chat.drafts.2["main"], 1);
    assert!(!other.delivery_busy() && other.suspend_native());
}
#[test]
fn drafts27_next_attachment_does_not_replace_prior_text() {
    let mut s = state();
    let mut prior = attempt();
    prior.file = None;
    s.chat.outbox.insert("main".into(), prior);
    s.chat.attached.insert("main".into(), vec![item(1)]);
    let data = s.chat.draft_snapshot();
    let p = &data.pending["main"];
    assert_eq!(p.key, "attempt");
    assert_eq!(p.text, "caption");
    assert_eq!(p.attachments, 0);
    assert_eq!(data.drafts.2["main"], 1);
}
#[test]
fn drafts27_partial_upload_and_unconfirmed_files() {
    let mut s = state();
    s.chat.outbox.insert("main".into(), attempt());
    s.apply(Reply::Uploaded(
        "main".into(),
        "attempt".into(),
        vec!["accepted".into()],
        Err(Error::Network),
    ));
    let p = s.chat.outbox.get_mut("main").unwrap();
    assert!(p.state == Delivery::Failed(Error::Network));
    let files = p.file.as_mut().unwrap();
    assert_eq!(files[0].uploaded.as_deref(), Some("accepted"));
    assert!(files[1].uploaded.is_none());
    files[1].uploaded = Some("second".into());
    let mut sent = Post {
        id: "created".into(),
        channel_id: "main".into(),
        user_id: "me".into(),
        pending_post_id: "attempt".into(),
        file_ids: Some(vec!["accepted".into()]),
        ..Default::default()
    };
    s.apply(Reply::Sent(
        "main".into(),
        "attempt".into(),
        Ok(sent.clone()),
    ));
    assert!(s.chat.outbox["main"].state == Delivery::Unknown);
    sent.file_ids.as_mut().unwrap().push("second".into());
    s.chat.reconcile(&[sent]);
    assert!(s.chat.outbox.is_empty());
}
#[test]
fn drafts27_removal_cancels_only_its_upload() {
    let mut s = state();
    s.chat.outbox.insert("main".into(), attempt());
    let mut nested = attempt();
    nested.root = "root".into();
    s.chat.outbox.insert("other:root".into(), nested);
    s.run("send", std::future::pending());
    s.run("thread-send", std::future::pending());
    s.live_event(Event::Removed("other".into()));
    assert!(s.running("send") && !s.running("thread-send"));
    assert!(s.chat.outbox.contains_key("main") && !s.chat.outbox.contains_key("other:root"));
}

#[test]
fn mac006_hidden_draft_waits_for_all_attachments() {
    let mut s = state();
    let mut p = attempt();
    for (i, f) in p.file.as_mut().unwrap().iter_mut().enumerate() {
        f.uploaded = Some(i.to_string());
    }
    s.chat.outbox.insert("other".into(), p);
    s.chat.hold_drafts(Some("other"));
    let mut sent = Post {
        id: "post".into(),
        user_id: "me".into(),
        channel_id: "other".into(),
        pending_post_id: "attempt".into(),
        file_ids: Some(vec!["0".into()]),
        ..Default::default()
    };
    s.chat.confirm("other", "attempt", &sent);
    assert_eq!(s.chat.draft_snapshot().pending["other"].text, "caption");
    sent.file_ids.as_mut().unwrap().push("1".into());
    s.chat.confirm("other", "attempt", &sent);
    assert!(!s.chat.draft_snapshot().pending.contains_key("other"));
}

#[test]
fn linux_reselection_keeps_newer_files_and_both_quotes_until_choice() {
    let mut s = state();
    let mut p = attempt();
    p.state = Delivery::Reselect(1);
    p.file = None;
    p.quote = Some("old".into());
    s.chat.outbox.insert("main".into(), p);
    s.chat.drafts.1.insert("main".into(), "next".into());
    s.chat.attached.insert("main".into(), vec![item(1)]);
    s.apply(Reply::Reselected(
        "main".into(),
        "attempt".into(),
        vec![item(2)],
    ));
    assert!(s.recovery_needs_quote("main"));
    assert_eq!(s.chat.attached["main"][0].id, 1);
    assert_eq!(s.chat.outbox["main"].file.as_ref().unwrap()[0].id, 2);
    s.recover_with_quote("main".into(), Some(RecoveryQuote::Earlier));
    assert_eq!(s.chat.attached["main"].len(), 2);
    assert_eq!(s.chat.drafts.1["main"], "old");
    assert!(!s.running("send"));
}
