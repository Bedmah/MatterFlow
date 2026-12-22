//! Synthetic disposable Mattermost only. Creates real posts and channels on loopback.
use matterflow::{
    api::{Api, Error},
    model::*,
    realtime::{Event, listen},
};
use tokio::{
    sync::mpsc,
    time::{Duration, timeout},
};
const LOCAL: &str = "http://127.0.0.1:18065";
async fn login(name: &str) -> (Api, User) {
    Api::new(LOCAL)
        .unwrap()
        .login(name, &std::env::var("FLOW_TEST_PASSWORD").unwrap(), "")
        .await
        .unwrap()
}
async fn run(a: &Api, u: &User, t: &str, c: Command) -> Option<Channel> {
    a.command(t, &u.id, &c).await.unwrap()
}
async fn wait(rx: &mut mpsc::Receiver<Event>, f: impl Fn(&Event) -> bool) {
    timeout(Duration::from_secs(8), async {
        loop {
            let e = rx.recv().await.unwrap();
            if f(&e) {
                break;
            }
        }
    })
    .await
    .unwrap()
}
#[tokio::test]
#[ignore = "local fixture with three synthetic accounts and flowcircle emoji"]
async fn collaboration() {
    let (a, anna) = login("flowanna").await;
    let (second, _) = login("flowanna").await;
    let (b, ivan) = login("flowivan").await;
    let (v, vera) = login("flowvera").await;
    let alias = format!("demo-{:08x}", rand::random::<u32>());
    let team = a
        .teams()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "flowlab")
        .unwrap()
        .id;
    let ch = a
        .channels(&team)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.name == "design")
        .unwrap()
        .id;
    assert!(
        a.media(&MediaKey::Avatar(ivan.id.clone(), ivan.last_picture_update))
            .await
            .unwrap()
            .len()
            > 100
    );
    let emoji = a
        .custom_emoji(0)
        .await
        .unwrap()
        .into_iter()
        .find(|v| v.name == "flowcircle")
        .unwrap();
    assert!(a.media(&MediaKey::Emoji(emoji.id)).await.unwrap().len() > 100);
    assert!(
        !a.statuses(std::slice::from_ref(&ivan.id))
            .await
            .unwrap()
            .is_empty()
    );
    let (tx, mut rx) = mpsc::channel(256);
    let task = tokio::spawn(listen(second.clone(), anna.id.clone(), tx, || {}));
    wait(&mut rx, |e| matches!(e, Event::Online)).await;
    println!("profiles, statuses, custom images OK");
    run(
        &a,
        &anna,
        &team,
        Command::Category(Category {
            display_name: alias.clone(),
            ..Default::default()
        }),
    )
    .await;
    wait(&mut rx, |e| matches!(e, Event::Categories)).await;
    let board = second.categories(&team).await.unwrap();
    let mut cat = board
        .iter()
        .find(|c| c.display_name == alias)
        .unwrap()
        .clone();
    let mut from = board
        .iter()
        .find(|c| c.channel_ids.contains(&ch))
        .unwrap()
        .clone();
    let mut original = from.clone();
    from.channel_ids.retain(|v| v != &ch);
    cat.channel_ids.push(ch.clone());
    run(
        &second,
        &anna,
        &team,
        Command::Move(vec![from.clone(), cat.clone()]),
    )
    .await;
    cat.display_name = "Группа проверки".into();
    cat.collapsed = true;
    cat.sorting = "manual".into();
    run(&a, &anna, &team, Command::Category(cat.clone())).await;
    let board = second.categories(&team).await.unwrap();
    assert!(
        board
            .iter()
            .any(|c| c.id == cat.id && c.collapsed && c.channel_ids.contains(&ch))
    );
    let mut order: Vec<_> = board.iter().map(|c| c.id.clone()).collect();
    order.rotate_left(1);
    run(&second, &anna, &team, Command::Order(order.clone())).await;
    assert_eq!(a.categories(&team).await.unwrap()[0].id, order[0]);
    order.rotate_right(1);
    run(&a, &anna, &team, Command::Order(order)).await;
    cat.channel_ids.clear();
    original.channel_ids.sort();
    run(&a, &anna, &team, Command::Move(vec![cat.clone(), original])).await;
    run(&a, &anna, &team, Command::RemoveCategory(cat.id)).await;
    assert!(
        second
            .categories(&team)
            .await
            .unwrap()
            .iter()
            .any(|v| v.channel_ids.contains(&ch))
    );
    run(&a, &anna, &team, Command::ReadChannels(vec![ch.clone()])).await;
    assert!(
        a.command(&team, &anna.id, &Command::ReadChannels(vec![]))
            .await
            .is_err()
    );
    println!("two-session category synchronization and batch read OK");
    let private = run(
        &a,
        &anna,
        &team,
        Command::Create("Проверка доступа".into(), alias.clone(), true),
    )
    .await
    .unwrap();
    run(
        &a,
        &anna,
        &team,
        Command::Join(private.id.clone(), ivan.id.clone(), true),
    )
    .await;
    assert!(b.participants(&private.id, 0).await.unwrap().len() >= 2);
    run(&b, &ivan, &team, Command::Mute(private.id.clone(), true)).await;
    let key = || format!("{}:{:016x}", anna.id, rand::random::<u64>());
    let p = a
        .send(&private.id, "Контрольная точка", &key(), "")
        .await
        .unwrap();
    for (api, u, em) in [
        (&a, &anna, "+1"),
        (&b, &ivan, "+1"),
        (&b, &ivan, "flowcircle"),
    ] {
        api.react(&u.id, &p.id, em, false).await.unwrap();
        wait(
            &mut rx,
            |e| matches!(e,Event::Reaction(r,false)if r.user_id==u.id&&r.emoji_name==em),
        )
        .await;
    }
    assert_eq!(a.get_post(&p.id).await.unwrap().reactions().len(), 3);
    b.react(&ivan.id, &p.id, "+1", true).await.unwrap();
    wait(
        &mut rx,
        |e| matches!(e,Event::Reaction(r,true)if r.user_id==ivan.id),
    )
    .await;
    assert_eq!(second.get_post(&p.id).await.unwrap().reactions().len(), 2);
    run(&a, &anna, &team, Command::Pin(p.id.clone(), true)).await;
    assert!(
        second
            .pinned(&private.id)
            .await
            .unwrap()
            .iter()
            .any(|v| v.id == p.id)
    );
    run(
        &a,
        &anna,
        &team,
        Command::Preference("flagged_post".into(), p.id.clone(), Some("true".into())),
    )
    .await;
    assert!(
        second
            .saved(&team)
            .await
            .unwrap()
            .iter()
            .any(|v| v.id == p.id)
    );
    run(
        &a,
        &anna,
        &team,
        Command::Preference("flagged_post".into(), p.id.clone(), None),
    )
    .await;
    println!("private channel, mute, pin, saved, WS reaction add/remove OK");
    let reply = b
        .send(
            &private.id,
            "Ответ",
            &format!("{}:{}", ivan.id, rand::random::<u64>()),
            &p.id,
        )
        .await
        .unwrap();
    assert!(
        a.thread_page(&p.id, None)
            .await
            .unwrap()
            .iter()
            .any(|v| v.id == reply.id)
    );
    run(&a, &anna, &team, Command::Follow(p.id.clone(), true)).await;
    assert!(a.tracked(&team).await.unwrap().iter().any(|v| v.id == p.id));
    // Only the disposable lab is writing these two posts and following them.
    let key = || format!("{}:{}", anna.id, rand::random::<u64>());
    let newer = a
        .send(&private.id, "Контрольная ветка", &key(), "")
        .await
        .unwrap();
    a.send(&private.id, "Первый ответ", &key(), &newer.id)
        .await
        .unwrap();
    run(&a, &anna, &team, Command::Follow(newer.id.clone(), true)).await;
    for post in [&p, &newer] {
        run(
            &a,
            &anna,
            &team,
            Command::Preference("flagged_post".into(), post.id.clone(), Some("true".into())),
        )
        .await;
    }
    let top = a
        .tracked_page(&team, None, 1)
        .await
        .unwrap()
        .threads
        .unwrap();
    assert_eq!(top[0].id, newer.id);
    let next = a
        .tracked_page(&team, Some(&top[0].id), 1)
        .await
        .unwrap()
        .threads
        .unwrap();
    assert_eq!(next[0].id, p.id);
    let (page0, more) = a.saved_page(&team, 0, 1).await.unwrap();
    let (page1, _) = a.saved_page(&team, 1, 1).await.unwrap();
    assert!(more);
    assert_eq!(page0[0].id, newer.id);
    assert_eq!(page1[0].id, p.id);
    for post in [&p, &newer] {
        run(
            &a,
            &anna,
            &team,
            Command::Preference("flagged_post".into(), post.id.clone(), None),
        )
        .await;
    }
    run(&a, &anna, &team, Command::Follow(newer.id.clone(), false)).await;
    println!("tracked before cursor and saved page 0/1 verified");
    a.read_thread(&team, &p.id, reply.create_at).await.unwrap();
    run(&a, &anna, &team, Command::Follow(p.id.clone(), false)).await;
    assert!(
        a.around_mode(&p.id, false)
            .await
            .unwrap()
            .1
            .posts
            .iter()
            .any(|v| v.id == p.id)
    );
    assert!(
        a.channel_page(&private.id, None, true)
            .await
            .unwrap()
            .iter()
            .all(|v| v.root_id.is_empty())
    );
    run(
        &a,
        &anna,
        &team,
        Command::Join(private.id.clone(), ivan.id.clone(), false),
    )
    .await;
    assert!(matches!(
        b.history(&private.id, None).await,
        Err(Error::Forbidden | Error::Missing)
    ));
    let group = run(
        &a,
        &anna,
        &team,
        Command::Group(vec![ivan.id.clone(), vera.id.clone()]),
    )
    .await
    .unwrap();
    assert_eq!(group.kind, "G");
    assert_eq!(a.participants(&group.id, 0).await.unwrap().len(), 3);
    println!("threads, CRT, context, access revocation and group OK");
    let path = std::env::temp_dir().join(format!("{alias}.txt"));
    let dst = path.with_extension("download");
    let size = 17 * 1024 * 1024;
    std::fs::write(&path, vec![42u8; size]).unwrap();
    let f = a.upload_path(&private.id, &path, |_, _| {}).await.unwrap();
    let g = a.upload_path(&private.id, &path, |_, _| {}).await.unwrap();
    let post = a
        .post_files(&private.id, "Передача", &key(), "", &[f, g])
        .await
        .unwrap();
    let post = a.get_post(&post.id).await.unwrap();
    assert_eq!(post.files().len(), 2);
    a.download_path(&post.files()[0], &dst, |_, _| {})
        .await
        .unwrap();
    assert_eq!(std::fs::metadata(&dst).unwrap().len(), size as u64);
    assert!(std::fs::read(&dst).unwrap().iter().all(|b| *b == 42));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(dst).unwrap();
    let _ = a.search_files(&team, &alias).await.unwrap();
    println!("two 17 MiB files, streaming download and file search OK");
    task.abort();
    for api in [a, second, b, v] {
        api.logout().await.unwrap();
        assert!(matches!(
            api.me().await,
            Err(Error::Expired | Error::Unauthorized)
        ))
    }
}

#[tokio::test]
#[ignore = "local fixture with synthetic account, posts 140 messages to a disposable private channel"]
async fn old_context_and_long_thread() {
    let (a, u) = login("flowanna").await;
    let t = a
        .teams()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "flowlab")
        .unwrap()
        .id;
    let slug = format!("history-{:08x}", rand::random::<u32>());
    let c = run(
        &a,
        &u,
        &t,
        Command::Create("Архив теста".into(), slug.clone(), true),
    )
    .await
    .unwrap();
    let ch = &c.id;
    let key = || format!("{}:{:016x}", u.id, rand::random::<u64>());
    let root = a.send(ch, "Длинный тред", &key(), "").await.unwrap();
    for i in 0..70 {
        a.send(ch, &format!("Ответ {i}"), &key(), &root.id)
            .await
            .unwrap();
    }
    let page = a.thread_page(&root.id, None).await.unwrap();
    let cursor = page.iter().find(|v| v.id != root.id).unwrap();
    let older = a
        .thread_page(&root.id, Some((&cursor.id, cursor.create_at)))
        .await
        .unwrap();
    println!(
        "thread: {} + {}, first newer {}, first older {}",
        page.len(),
        older.len(),
        cursor.message,
        older.iter().find(|v| v.id != root.id).unwrap().message
    );
    assert_eq!(
        page.iter()
            .chain(&older)
            .map(|p| &p.id)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        71
    );
    for i in 0..70 {
        a.send(ch, &format!("Строка {i}"), &key(), "")
            .await
            .unwrap();
    }
    let recent = a.channel_page(ch, None, true).await.unwrap();
    assert!(recent.iter().all(|p| p.id != root.id));
    let old = a.around_mode(&root.id, false).await.unwrap().1.posts;
    assert!(old.iter().any(|v| v.id == root.id));
    assert!(old.len() > 1);
    a.react(&u.id, &root.id, "rocket", false).await.unwrap();
    assert!(
        a.get_post(&root.id)
            .await
            .unwrap()
            .reactions()
            .iter()
            .any(|r| r.emoji_name == "rocket")
    );
    println!("old post context {} posts, thread reactions OK", old.len());
    a.logout().await.unwrap();
}
#[tokio::test]
#[ignore = "local unlicensed Team Edition 12.1.1 fixture"]
async fn server_drafts_and_feature_gate() {
    let (a, user) = login("flowanna").await;
    assert!(!user.id.is_empty());
    let (b, _) = login("flowanna").await;
    let team = a
        .teams()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "flowlab")
        .unwrap()
        .id;
    let ch = a
        .channels(&team)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.name == "design")
        .unwrap()
        .id;
    let found = a.people("flowivan").await.unwrap();
    let contact = found.iter().find(|u| u.username == "flowivan").unwrap();
    for q in [&contact.first_name, &contact.last_name, &contact.email] {
        if !q.is_empty() {
            assert!(
                a.people(q)
                    .await
                    .unwrap()
                    .iter()
                    .any(|u| u.id == contact.id)
            );
        }
    }
    assert!(!a.find_emoji("flowcircle").await.unwrap().is_empty());
    a.emoji_by_name("flowcircle").await.unwrap();
    let mut post = WorkingPost {
        message: "Синхронизация черновика".to_owned(),
        channel_id: ch.clone(),
        ..Default::default()
    };
    post.fields
        .insert("user_id".to_owned(), serde_json::Value::String(user.id));
    let existing = a.working_posts(&team, false).await.unwrap();
    assert!(
        !existing
            .iter()
            .any(|p| p.channel_id == ch && p.root_id.is_empty() && p.message != post.message)
    );
    a.save_work(&post, false).await.unwrap();
    let fresh = b
        .working_posts(&team, false)
        .await
        .unwrap()
        .into_iter()
        .find(|v| v.message == post.message && v.channel_id == ch)
        .unwrap();
    b.remove_work(&fresh, false).await.unwrap();
    assert!(
        !a.working_posts(&team, false)
            .await
            .unwrap()
            .iter()
            .any(|p| p.channel_id == ch && p.message == post.message)
    );
    post.scheduled_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
        + 3600000;
    assert!(matches!(
        a.save_work(&post, true).await,
        Err(Error::Rejected(400))
    ));
    a.logout().await.unwrap();
    b.logout().await.unwrap();
}

#[tokio::test]
#[ignore = "requires synthetic loopback Mattermost with flowlab"]
async fn favorite_handoff_and_typing_root() {
    let (a, anna) = login("flowanna").await;
    let (second, _) = login("flowanna").await;
    let (b, ivan) = login("flowivan").await;
    let team = a
        .teams()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "flowlab")
        .unwrap()
        .id;
    let ch = a
        .channels(&team)
        .await
        .unwrap()
        .into_iter()
        .find(|v| v.name == "design")
        .unwrap()
        .id;
    let (tx, mut rx) = mpsc::channel(256);
    let task = tokio::spawn(listen(second.clone(), anna.id.clone(), tx, || {}));
    wait(&mut rx, |e| matches!(e, Event::Online)).await;
    let board = a.categories(&team).await.unwrap();
    let orig = board
        .iter()
        .find(|c| c.channel_ids.contains(&ch))
        .unwrap()
        .clone();
    let fav = board
        .iter()
        .find(|c| c.kind == "favorites")
        .unwrap()
        .clone();
    assert_ne!(orig.id, fav.id);
    let mut from = orig.clone();
    from.channel_ids.retain(|v| v != &ch);
    let mut to = fav.clone();
    to.channel_ids.push(ch.clone());
    run(&a, &anna, &team, Command::Move(vec![from, to])).await;
    let pushed = timeout(Duration::from_secs(5), async {
        while let Some(e) = rx.recv().await {
            if matches!(e, Event::Categories) {
                return true;
            }
        }
        false
    })
    .await;
    let observed = second.categories(&team).await;
    run(
        &second,
        &anna,
        &team,
        Command::Move(vec![fav, orig.clone()]),
    )
    .await;
    assert!(pushed.unwrap_or_default());
    assert!(
        observed
            .unwrap()
            .iter()
            .any(|c| c.kind == "favorites" && c.channel_ids.contains(&ch))
    );
    assert!(
        a.categories(&team)
            .await
            .unwrap()
            .iter()
            .any(|c| c.id == orig.id && c.channel_ids.contains(&ch))
    );
    println!("confirmed favorite and return across sessions");
    let parent = a
        .history(&ch, None)
        .await
        .unwrap()
        .into_iter()
        .find(|p| p.root_id.is_empty() && p.delete_at == 0)
        .unwrap()
        .id;
    let (itx, mut irx) = mpsc::channel(256);
    let (send, recv) = mpsc::channel(4);
    let itask = tokio::spawn(matterflow::realtime::listen_active(
        b,
        ivan.id.clone(),
        itx,
        || {},
        recv,
    ));
    wait(&mut irx, |e| matches!(e, Event::Online)).await;
    send.send((ch.clone(), parent.clone())).await.unwrap();
    wait(&mut rx,|e|matches!(e,Event::Typing(channel,user,root) if channel==&ch && user==&ivan.id && root==&parent)).await;
    itask.abort();
    task.abort();
}

#[tokio::test]
#[ignore = "only isolated local Mattermost fixture"]
async fn pins_across_chat_types() {
    let (a, anna) = login("flowanna").await;
    let (b, ivan) = login("flowivan").await;
    let (v, vera) = login("flowvera").await;
    let team = a
        .teams()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "flowlab")
        .unwrap()
        .id;
    let dm = a.direct(&anna.id, &ivan.id).await.unwrap();
    let group = run(
        &a,
        &anna,
        &team,
        Command::Group(vec![ivan.id.clone(), vera.id]),
    )
    .await
    .unwrap();
    let key = rand::random::<u32>();
    let public = run(
        &a,
        &anna,
        &team,
        Command::Create("Проверка булавки".into(), format!("pins-open-{key}"), false),
    )
    .await
    .unwrap();
    let private = run(
        &a,
        &anna,
        &team,
        Command::Create(
            "Проверка булавки".into(),
            format!("pins-closed-{key}"),
            true,
        ),
    )
    .await
    .unwrap();
    for ch in [&public, &private] {
        run(
            &a,
            &anna,
            &team,
            Command::Join(ch.id.clone(), ivan.id.clone(), true),
        )
        .await;
    }
    for (ch, kind) in [(dm, "D"), (group, "G"), (public, "O"), (private, "P")] {
        assert_eq!(ch.kind, kind);
        let root = b
            .send(&ch.id, "Root", &format!("root-{kind}-{key}"), "")
            .await
            .unwrap();
        let child = b
            .send(&ch.id, "Reply", &format!("reply-{kind}-{key}"), &root.id)
            .await
            .unwrap();
        for p in [&child, &root] {
            run(&a, &anna, &team, Command::Pin(p.id.clone(), true)).await;
            let pinned = b.pinned(&ch.id).await.unwrap();
            assert!(pinned.iter().all(|v| v.channel_id == ch.id && v.is_pinned));
            assert!(
                pinned
                    .iter()
                    .any(|v| v.id == p.id && v.root_id == p.root_id)
            );
            let target = a.get_post(&p.id).await.unwrap();
            let center = if !target.root_id.is_empty() {
                a.get_post(&target.root_id).await.unwrap()
            } else {
                target
            };
            let (_, window) = a.around_center(center, false).await.unwrap();
            assert!(window.posts.iter().any(|v| v.id == root.id));
            assert!(window.posts.iter().all(|v| v.root_id.is_empty()));
            assert!(
                a.thread_page(&root.id, None)
                    .await
                    .unwrap()
                    .iter()
                    .any(|v| v.id == child.id)
            );
            if kind == "D" {
                assert!(
                    a.around_mode(&child.id, true)
                        .await
                        .unwrap()
                        .1
                        .posts
                        .iter()
                        .any(|v| v.id == child.id)
                );
            }
            run(&a, &anna, &team, Command::Pin(p.id.clone(), false)).await;
            assert!(!b.pinned(&ch.id).await.unwrap().iter().any(|v| v.id == p.id));
        }
        println!("PASS {kind} root, reply, cross-client pin, history, thread and unpin");
    }
    for api in [a, b, v] {
        api.logout().await.unwrap();
    }
}
