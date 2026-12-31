//! Two sessions of a synthetic user and an independent sender. Only run
//! against the disposable loopback fixture also used by tests/extended.rs.
use matterflow::{
    api::Api,
    realtime::{Event, listen},
};
use tokio::{
    sync::mpsc,
    time::{Duration, timeout},
};

async fn wait(rx: &mut mpsc::Receiver<Event>, label: &str, check: impl Fn(&Event) -> bool) {
    timeout(Duration::from_secs(12), async {
        while let Some(event) = rx.recv().await {
            if let Event::Offline(reason, _) = event {
                panic!("offline: {reason:?}");
            }
            if check(&event) {
                return;
            }
        }
        panic!("unexpected socket close")
    })
    .await
    .unwrap_or_else(|_| panic!("missing {label}"));
}

#[tokio::test]
#[ignore = "requires disposable Mattermost on 127.0.0.1:18065 with flowlab and FLOW_TEST_PASSWORD"]
async fn two_devices_read_unread_and_newer_post() {
    let password = std::env::var("FLOW_TEST_PASSWORD").unwrap();
    let client = || Api::new("http://127.0.0.1:18065").unwrap();
    let (linux, me) = client().login("flowanna", &password, "").await.unwrap();
    let (remote, other) = client().login("flowanna", &password, "").await.unwrap();
    let (sender, _) = client().login("flowivan", &password, "").await.unwrap();
    assert_eq!(me.id, other.id);
    let team = linux
        .teams()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "flowlab")
        .unwrap();
    let channels = linux.channels(&team.id).await.unwrap();
    let channel = |name: &str| channels.iter().find(|c| c.name == name).unwrap().id.clone();
    let a = channel("design");
    let b = channel("testing");
    let (tx, mut rx) = mpsc::channel(128);
    let task = tokio::spawn(listen(linux.clone(), me.id.clone(), tx, || {}));
    wait(&mut rx, "hello", |e| matches!(e, Event::Online)).await;
    let run = rand::random::<u64>();
    for (i, id) in [&a, &b].into_iter().enumerate() {
        let p = sender
            .send(id, "read sync fixture", &format!("new-{run}-{i}"), "")
            .await
            .unwrap();
        wait(
            &mut rx,
            "new post",
            |e| matches!(e,Event::Post(post,_) if post.id==p.id),
        )
        .await;
    }
    let before_a = linux.own_membership(&a, &me.id).await.unwrap();
    let before_b = linux.own_membership(&b, &me.id).await.unwrap();
    remote.view(&a).await.unwrap();
    wait(
        &mut rx,
        "remote view",
        |e| matches!(e,Event::Viewed(id) if id.is_empty() || id==&a),
    )
    .await;
    let after_a = linux.own_membership(&a, &me.id).await.unwrap();
    let after_b = linux.own_membership(&b, &me.id).await.unwrap();
    assert!(after_a.msg_count > before_a.msg_count);
    assert_eq!(
        (after_b.msg_count, after_b.last_viewed_at),
        (before_b.msg_count, before_b.last_viewed_at)
    );
    let mark = remote.unread_tail(&a, &me.id, true, false).await.unwrap();
    wait(
        &mut rx,
        "manual unread",
        |e| matches!(e,Event::ExplicitUnread(id,..) if id==&a),
    )
    .await;
    assert!(mark.msg_count < after_a.msg_count);
    assert_eq!(
        linux.own_membership(&a, &me.id).await.unwrap().msg_count,
        mark.msg_count
    );
    remote.view(&a).await.unwrap();
    wait(
        &mut rx,
        "second view",
        |e| matches!(e,Event::Viewed(id) if id.is_empty() || id==&a),
    )
    .await;
    // Mattermost timestamps have millisecond resolution.
    tokio::time::sleep(Duration::from_millis(10)).await;
    let fresh = sender
        .send(&a, "later post", &format!("later-{run}"), "")
        .await
        .unwrap();
    wait(
        &mut rx,
        "later post",
        |e| matches!(e,Event::Post(post,_) if post.id==fresh.id),
    )
    .await;
    let cursor = linux.own_membership(&a, &me.id).await.unwrap();
    assert_eq!(cursor.msg_count, after_a.msg_count);
    assert!(cursor.last_viewed_at < fresh.create_at);
    task.abort();
    for api in [linux, remote, sender] {
        api.logout().await.unwrap();
    }
}
