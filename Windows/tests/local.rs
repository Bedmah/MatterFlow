//! Opt-in. Only a disposable Mattermost on the fixed loopback port.
use matterflow::{
    api::{Api, Error},
    realtime::{Event, listen},
};
use tokio::{
    sync::mpsc,
    time::{Duration, Instant, timeout},
};

const LOCAL: &str = "http://127.0.0.1:18065";
async fn until(rx: &mut mpsc::Receiver<Event>, matches: impl Fn(&Event) -> bool) {
    timeout(Duration::from_secs(12), async {
        loop {
            let e = rx.recv().await.unwrap();
            if let Event::Offline(reason, _) = e {
                panic!("socket failed: {reason:?}")
            }
            if matches(&e) {
                break;
            }
        }
    })
    .await
    .expect("expected socket event");
}
#[tokio::test]
#[ignore = "requires isolated Team Edition fixture and FLOW_TEST_PASSWORD"]
async fn local_roundtrip() {
    let pw = std::env::var("FLOW_TEST_PASSWORD").unwrap();
    let start = Instant::now();
    let site = Api::new(LOCAL).unwrap().probe().await.unwrap();
    println!("server {}, probe {:?}", site.version, start.elapsed());
    assert!(site.password_allowed);
    assert!(matches!(
        Api::new(LOCAL)
            .unwrap()
            .login("flowanna", "definitely-wrong", "")
            .await,
        Err(Error::Login)
    ));
    let start = Instant::now();
    let (a, anna) = Api::new(LOCAL)
        .unwrap()
        .login("flowanna", &pw, "")
        .await
        .unwrap();
    println!("login + me {:?}", start.elapsed());
    let a = Api::restore(&a.session(&anna)).unwrap();
    assert_eq!(a.me().await.unwrap().id, anna.id);
    let (b, ivan) = Api::new(LOCAL)
        .unwrap()
        .login("flowivan@example.invalid", &pw, "")
        .await
        .unwrap();
    let teams = a.teams().await.unwrap();
    assert!(teams.len() >= 2);
    let t = teams.iter().find(|t| t.name == "flowlab").unwrap();
    let dm = a.direct(&anna.id, &ivan.id).await.unwrap();
    assert_eq!(dm.peer(&anna.id), Some(ivan.id.as_str()));
    let channels = a.channels(&t.id).await.unwrap();
    assert!(channels.iter().any(|c| c.id == dm.id));
    let ch = &channels.iter().find(|c| c.name == "design").unwrap().id;
    assert!(
        a.members(&t.id)
            .await
            .unwrap()
            .iter()
            .any(|m| m.channel_id == *ch)
    );
    assert_eq!(
        a.profiles(&[ivan.id.clone(), anna.id.clone()])
            .await
            .unwrap()
            .len(),
        2
    );
    let start = Instant::now();
    let (tx, mut rx) = mpsc::channel(24);
    let job = tokio::spawn(listen(a.clone(), anna.id.clone(), tx, || {}));
    until(&mut rx, |e| matches!(e, Event::Online)).await;
    println!("WebSocket hello {:?}", start.elapsed());
    let new_id = || format!("{}:{:016x}", ivan.id, rand::random::<u64>());
    let ack = b
        .send(
            &dm.id,
            "Анна, привет! Как проходит проверка?",
            &new_id(),
            "",
        )
        .await
        .unwrap();
    until(&mut rx, |e| matches!(e,Event::Post(p,true) if p.id==ack.id)).await;
    assert!(
        a.history(&dm.id, None)
            .await
            .unwrap()
            .iter()
            .any(|p| p.id == ack.id)
    );
    let people = a.people("flowivan").await.unwrap();
    assert!(people.iter().any(|u| u.id == ivan.id));
    let data = "Привет из MatterFlow".as_bytes().to_vec();
    let file = a.upload(ch, "flow.txt", data.clone()).await.unwrap();
    let uploaded = a
        .post_with_file(ch, "Attachment", &new_id(), "", Some(&file))
        .await
        .unwrap();
    assert_eq!(a.download(&file).await.unwrap(), data);
    let fetched = a
        .history(ch, None)
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.id == uploaded.id)
        .unwrap();
    assert!(
        fetched
            .metadata
            .unwrap()
            .files
            .unwrap()
            .iter()
            .any(|f| f.id == file)
    );
    a.delete(&uploaded.id).await.unwrap();
    let key = new_id();
    let p = b.send(ch, "Проверка MatterFlow", &key, "").await.unwrap();
    until(
        &mut rx,
        |e| matches!(e,Event::Post(evt,true) if evt.id==p.id),
    )
    .await;
    let same = b.send(ch, "Проверка MatterFlow", &key, "").await.unwrap();
    assert_eq!(same.id, p.id);
    assert!(
        a.search(&t.id, "MatterFlow")
            .await
            .unwrap()
            .iter()
            .any(|r| r.id == p.id)
    );
    b.edit(&p.id, "Макет обновлён").await.unwrap();
    until(
        &mut rx,
        |e| matches!(e,Event::Post(evt,false) if evt.id==p.id && evt.message=="Макет обновлён"),
    )
    .await;
    let reply = a
        .send(ch, "Спасибо, смотрю!", &new_id(), &p.id)
        .await
        .unwrap();
    assert!(
        a.thread(&p.id)
            .await
            .unwrap()
            .iter()
            .any(|r| r.id == reply.id)
    );
    a.react(&anna.id, &p.id, "+1", false).await.unwrap();
    until(&mut rx, |e| matches!(e, Event::Reaction(_, false))).await;
    a.react(&anna.id, &p.id, "+1", true).await.unwrap();
    a.view(ch).await.unwrap();
    assert!(
        a.history(ch, Some(&reply.id))
            .await
            .unwrap()
            .iter()
            .any(|r| r.id == p.id)
    );
    a.delete(&reply.id).await.unwrap();
    b.delete(&p.id).await.unwrap();
    until(&mut rx, |e| matches!(e,Event::Deleted(_,id) if id==&p.id)||matches!(e,Event::DeletedAt(pos) if pos.id==p.id)).await;
    assert!(
        !a.history(ch, None)
            .await
            .unwrap()
            .iter()
            .any(|r| r.id == p.id)
    );
    let other = a
        .channels(&teams.iter().find(|t| t.name == "north").unwrap().id)
        .await
        .unwrap();
    let private = &other.iter().find(|c| c.kind == "O").unwrap().id;
    assert!(matches!(
        b.history(private, None).await,
        Err(Error::Forbidden | Error::Missing)
    ));
    job.abort();
    b.logout().await.unwrap();
    a.logout().await.unwrap();
    assert!(matches!(a.me().await, Err(Error::Expired)));
}
