use super::*;
fn fixture(ctx: &Context) -> App {
    let mut a = super::ktalk_tests::fixture(ctx);
    let c = &mut a.state.chat;
    c.channels[1].name = "design".into();
    c.extra.categories.push(Category {
        id: "ch".into(),
        kind: "channels".into(),
        display_name: "Каналы".into(),
        channel_ids: c.channels.iter().map(|ch| ch.id.clone()).collect(),
        ..Default::default()
    });
    let id = "b".repeat(26);
    let now = jiff::Timestamp::now().as_millisecond();
    let t = c.extra.cache.entry(id.clone()).or_default();
    for (i, text) in [
        "Какой вариант оставим для главного экрана?",
        "Второй, там удобнее навигация.",
        "Хорошо, подготовлю макет к встрече.",
    ]
    .iter()
    .enumerate()
    {
        t.upsert(Post {
            id: ["j", "k", "l"][i].repeat(26),
            user_id: if i == 1 {
                c.me.id.clone()
            } else {
                "u".repeat(26)
            },
            channel_id: id.clone(),
            create_at: now - (3 - i as i64) * 60000,
            message: text.to_string(),
            ..Default::default()
        });
    }
    ctx.data_mut(|d| d.insert_temp(Id::new("qa_name"), "design".to_string()));
    a
}
fn rect(ctx: &Context, key: &str) -> Rect {
    ctx.data(|d| d.get_temp::<Rect>(Id::new(key))).expect(key)
}
fn frame(ctx: &Context, a: &mut App, w: f32, events: Vec<Event>) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(place(0., 0., w, 715.)),
            events,
            ..Default::default()
        },
        |ctx| a.workspace(ctx),
    )
}
fn press(pos: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Default::default(),
        },
    ]
}
#[test]
fn split_replacement_invalidates_equal_layout_versions() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let id = "b".repeat(26);
    a.state.pin_side(id.clone());
    a.state.chat.split.loaded = true;
    let base = a.state.chat.extra.cache[&id].posts[0].clone();
    let post = |n: i64| Post {
        id: format!("{n:026}"), create_at: base.create_at + n * 1000,
        message: format!("replacement-{n}"), ..base.clone()
    };
    let paint = |a: &mut App| {
        let out = frame(&ctx,a,1350.,vec![]);
        out.shapes.into_iter().filter_map(|s| match s.shape {
            Shape::Text(t) if t.pos.x > 790. => Some(t.galley.text().to_owned()),
            _ => None,
        }).collect::<Vec<_>>().join("\n")
    };
    let mut old = matterflow::timeline::Timeline::default();
    old.page((1..=4).map(post).collect());
    a.state.chat.extra.cache.insert(id.clone(),old);
    for _ in 0..15 { let _ = paint(&mut a); }
    assert!(paint(&mut a).contains("replacement-4"));
    for shorter in [false,true] {
        let mut next = matterflow::timeline::Timeline::default();
        if shorter {
            next.page(vec![post(11),post(13)]);
            next.deleted_reply(&post(12));
        } else {
            next.page((6..=9).map(post).collect());
        }
        let prior = a.state.chat.extra.cache.insert(id.clone(),next).unwrap();
        assert_eq!(prior.version, a.state.chat.extra.cache[&id].version);
        let text = paint(&mut a);
        assert!(text.contains(if shorter {"replacement-13"} else {"replacement-9"}), "{text}");
        assert!(!text.contains("replacement-4"));
    }
}
#[test]
fn split_geometry_and_theme() {
    for (width, light) in [(1280, false), (1050, true), (810, false)] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        a.light = light;
        a.state.pin_side("b".repeat(26));
        a.state.chat.split.loaded = true;
        if let Some(dir) = std::env::var_os("MF_SHOT_DIR") {
            capture(
                &ctx,
                &dir,
                format!("split-{width}.png"),
                width,
                light,
                |ctx| a.workspace(ctx),
            );
        }
        for _ in 0..15 {
            let _ = frame(&ctx, &mut a, width as f32, vec![]);
        }
        if width <= 810 {
            assert!(!a.state.chat.split.id.is_empty());
            continue;
        }
        let l = rect(&ctx, "qa_main_scroll");
        let r = rect(&ctx, "qa_split_scroll");
        let editor = rect(&ctx, "qa_split_editor");
        assert!(
            l.right() <= r.left() && r.bottom() <= editor.top() && r.right() <= width as f32 + 1.,
            "{l:?} {r:?} {editor:?}"
        );
        assert!(r.width() > 250. && l.width() > 275.);
        assert!(!a.state.running("sidebar-read"));
    }
}
#[test]
fn split_drag_type_send_close() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let left = "a".repeat(26);
    let right = "b".repeat(26);
    *a.state.chat.drafts.text(&left) = "Черновик".into();
    let f = |a: &mut App, e| {
        let _ = frame(&ctx, a, 1280., e);
    };
    for _ in 0..6 {
        f(&mut a, vec![]);
    }
    let start = rect(&ctx, "qa_channel").center();
    let end = pos2(1080., 320.);
    f(&mut a, press(start, true));
    for n in 1..=7 {
        f(
            &mut a,
            vec![Event::PointerMoved(start.lerp(end, n as f32 / 7.))],
        );
    }
    assert!(nav::Chats::current(&ctx, &a.state.chat).is_some());
    f(&mut a, press(end, false));
    assert_eq!(a.state.chat.split.id, right);
    a.state.chat.split.loaded = true;
    let mut widths = vec![];
    for _ in 0..22 {
        f(&mut a, vec![]);
        widths.push(rect(&ctx, "qa_main_scroll").width());
    }
    assert!(
        widths.windows(2).all(|p| p[1] <= p[0] + 1.) && widths[0] > widths[16] + 90.,
        "{widths:?}"
    );
    let at = rect(&ctx, "qa_split_editor").center();
    for down in [true, false] {
        f(&mut a, press(at, down));
    }
    f(&mut a, vec![Event::Text("Справа".into())]);
    assert_eq!(a.state.chat.drafts.get(&left), "Черновик");
    assert_eq!(a.state.chat.drafts.get(&right), "Справа");
    assert!(a.state.chat.outbox.is_empty());
    let send = rect(&ctx, "qa_split_send").center();
    for down in [true, false] {
        f(&mut a, press(send, down));
    }
    assert!(a.state.chat.outbox.contains_key(&right) && !a.state.chat.outbox.contains_key(&left));
    assert_eq!(a.state.chat.current, left);
    *a.state.chat.drafts.text(&right) = "Сохранить".into();
    let close = rect(&ctx, "qa_split_close").center();
    for down in [true, false] {
        f(&mut a, press(close, down));
    }
    for _ in 0..20 {
        f(&mut a, vec![]);
    }
    assert_eq!(a.state.chat.split.id, "");
    assert_eq!(a.state.chat.current, left);
    assert_eq!(a.state.chat.drafts.get(&right), "Сохранить");
    assert_eq!(a.state.chat.drafts.get(&left), "Черновик");
}
#[test]
fn split_switch_and_scoping() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let id = "b".repeat(26);
    a.state.pin_side(id.clone());
    a.state.chat.split.loaded = true;
    let mut next = a.state.chat.channels[1].clone();
    next.id = "c".repeat(26);
    a.state.chat.channels.push(next.clone());
    a.state.open(next.id);
    for _ in 0..4 {
        let _ = frame(&ctx, &mut a, 1280., vec![]);
    }
    assert!(a.state.chat.pinned(&id));
    assert_eq!(a.state.chat.extra.cache[&id].posts.len(), 3);
    a.state.open(id.clone());
    let _ = frame(&ctx, &mut a, 1280., vec![]);
    assert_eq!(a.state.chat.feed.posts.len(), 3);
    a.state.open("a".repeat(26));
    assert!(a.state.chat.pinned(&id));
    a.state.chat.drag_nonce += 1;
    assert!(!a.state.chat.valid_slot(&id));
    a.process_side(&ctx);
    assert!(a.state.chat.split.id.is_empty());
}
#[test]
fn split_long_scroll_switch_no_motion() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let id = "b".repeat(26);
    a.state.pin_side(id.clone());
    a.state.chat.split.loaded = true;
    let feed = a.state.chat.extra.cache.get_mut(&id).unwrap();
    let mut post = feed.posts[0].clone();
    for i in 0..95 {
        post.id = format!("{i:026}");
        post.create_at += 10000;
        post.message = format!("Макет номер {i} для проверки прокрутки");
        feed.upsert(post.clone());
    }
    for _ in 0..18 {
        let _ = frame(&ctx, &mut a, 1310., vec![]);
    }
    assert!(a.side_layout.split_position().1);
    let r = rect(&ctx, "qa_split_scroll");
    let _ = frame(
        &ctx,
        &mut a,
        1310.,
        vec![
            Event::PointerMoved(r.center()),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., 510.),
                modifiers: Default::default(),
            },
        ],
    );
    for _ in 0..50 {
        let _ = frame(&ctx, &mut a, 1310., vec![]);
    }
    let before = a.side_layout.split_position();
    assert!(!before.1 && before.0 > 0.);
    let mut next = a.state.chat.channels[1].clone();
    next.id = "c".repeat(26);
    a.state.chat.channels.push(next.clone());
    a.state.open(next.id);
    post.id = "d".repeat(26);
    post.create_at += 10000;
    a.state.qa_post(&post, false);
    for _ in 0..10 {
        let _ = frame(&ctx, &mut a, 1310., vec![]);
    }
    let after = a.side_layout.split_position();
    assert!(
        !after.1 && (before.0 - after.0).abs() < 2.,
        "{before:?} -> {after:?}"
    );
    assert!(
        a.state.chat.extra.cache[&id]
            .posts
            .iter()
            .any(|p| p.id == post.id)
    );
    assert!(a.state.chat.feed.posts.is_empty());
    ctx.style_mut(|s| s.animation_time = 0.);
    a.state.chat.split.closing = true;
    let _ = frame(&ctx, &mut a, 1310., vec![]);
    assert!(a.state.chat.split.id.is_empty());
}

#[test]
fn split_loopback_send_with_late_confirmation() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Instant,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let s = &mut a.state;
    s.chat.online = false;
    s.api = Some(
        matterflow::api::Api::restore(
            &serde_json::from_value(
                serde_json::json!({"base":base,"user_id":"m".repeat(26),"token":"fixture"}),
            )
            .unwrap(),
        )
        .unwrap(),
    );
    let left = "a".repeat(26);
    let right = "b".repeat(26);
    s.pin_side(right.clone());
    *s.chat.drafts.text(&left) = "Оставить слева".into();
    *s.chat.drafts.text(&right) = "Отправить справа".into();
    s.send_to(right.clone(), false);
    let start = Instant::now();
    let mut sent = 0;
    'server: while start.elapsed() < Duration::from_secs(5) {
        if let Ok((mut client, _)) = listener.accept() {
            client.set_nonblocking(false).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut raw = vec![];
            let payload = loop {
                let mut buf = [0; 4096];
                let n = client.read(&mut buf).unwrap();
                assert!(n > 0);
                raw.extend_from_slice(&buf[..n]);
                if raw.starts_with(b"GET ") {
                    // tick can refresh the simulated user independently of the pending POST.
                    write!(client,"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n[]").unwrap();
                    s.tick();
                    continue 'server;
                }
                if raw.len() >= 20 {
                    assert!(
                        raw.starts_with(b"POST /api/v4/posts "),
                        "unexpected request {:?}",
                        String::from_utf8_lossy(&raw[..20])
                    );
                }
                if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                    && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw[i + 4..])
                {
                    break v;
                }
            };
            assert!(raw.starts_with(b"POST /api/v4/posts "));
            assert_eq!(payload["channel_id"], right);
            assert_eq!(payload["message"], "Отправить справа");
            sent += 1;
            let response=serde_json::json!({"id":"t".repeat(26),"channel_id":right,"user_id":s.chat.me.id,"message":payload["message"],"pending_post_id":payload["pending_post_id"],"create_at":jiff::Timestamp::now().as_millisecond()}).to_string();
            write!(client,"HTTP/1.1 201 Created\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{response}",response.len()).unwrap();
        }
        if sent > 0 {
            s.tick();
        }
        if !s.running("send") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(sent, 1);
    assert!(!s.chat.outbox.contains_key(&right));
    assert_eq!(s.chat.drafts.get(&left), "Оставить слева");
    assert!(
        s.chat.extra.cache[&right]
            .posts
            .iter()
            .any(|p| p.id == "t".repeat(26))
    );
    assert!(s.chat.feed.posts.iter().all(|p| p.channel_id == left));
}
fn click_test(ctx: &Context, a: &mut App, w: f32, key: &str) {
    let pt = rect(ctx, key).center();
    for down in [true, false] {
        let _ = frame(ctx, a, w, press(pt, down));
    }
}
#[test]
fn closing_pinned_menu_after_resize_keeps_first_keystroke() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let left = a.state.chat.current.clone();
    let right = "b".repeat(26);
    a.dock.cfg.animations = false;
    a.dock.cfg.text_size = 20;
    a.state.pin_side(right.clone());
    a.state.chat.split.loaded = true;
    // Keep the right pane compact enough to show the overflow menu at both widths.
    ctx.data_mut(|d| d.insert_temp(Id::new(("split-ratio", false)), 0.03_f32));
    *a.state.chat.drafts.text(&left) = "left".into();
    *a.state.chat.drafts.text(&right) = "right".into();
    a.dock.cfg.strip = 0;
    a.dock.cfg.mm = true;
    a.dock.page = Page::Mattermost;
    a.dock.welcome = false;
    a.dock.mm_started = true;
    let draw = |a: &mut App, width, events| {
        let input = RawInput { screen_rect: Some(place(0., 0., width, 710.)), events, ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            a.fit_window(ctx);
            ctx.style_mut(|v| v.animation_time = 0.);
            motion::begin(ctx, false, false);
            a.surface(ctx);
        });
    };
    let settle = |a: &mut App, width| {
        for _ in 0..7 { draw(a, width, vec![]); }
    };
    settle(&mut a, 1010.);
    let id = Id::new(("compose", &a.state.chat.dm_scope, &right));
    let more = ctx.data(|d| d.get_temp::<Rect>(id.with("qa-more"))).unwrap();
    for down in [true, false] { draw(&mut a, 1010., press(more.center(), down)); }
    settle(&mut a, 1010.);
    assert!(Popup::is_any_open(&ctx));
    settle(&mut a, 1320.);
    settle(&mut a, 1010.);
    assert!(Popup::is_any_open(&ctx));
    let editor = rect(&ctx, "qa_split_editor").center();
    for down in [true, false] { draw(&mut a, 1010., press(editor, down)); }
    settle(&mut a, 1010.);
    draw(&mut a, 1010., vec![Event::Text("#".into())]);
    assert_eq!(a.state.chat.drafts.get(&left), "left");
    assert!(a.state.chat.drafts.get(&right).contains('#'));
}

#[test]
fn emoji_insertion_keeps_following_input_in_the_pinned_chat() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let left = a.state.chat.current.clone();
    let right = "b".repeat(26);
    a.state.pin_side(right.clone());
    a.state.chat.split.loaded = true;
    *a.state.chat.drafts.text(&left) = "unsent".into();
    let draw = |a: &mut App, events| {
        let input = RawInput { screen_rect: Some(place(0., 0., 1160., 715.)), events, ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            a.workspace(ctx);
            a.popups(ctx);
        });
    };
    let settle = |a: &mut App| {
        for _ in 0..8 { draw(a, vec![]); }
    };
    settle(&mut a);
    a.state.chat.extra.picker = Some(format!("draft/{right}"));
    settle(&mut a);
    let pos = rect(&ctx, "qa_emoji").center();
    draw(&mut a, vec![Event::PointerMoved(pos)]);
    for down in [true, false] { draw(&mut a, press(pos, down)); }
    settle(&mut a);
    assert!(a.state.chat.drafts.has(&right));
    draw(&mut a, vec![Event::Text("next".into())]);
    assert_eq!(a.state.chat.drafts.text(&left), "unsent");
    assert!(a.state.chat.drafts.text(&right).contains("next"));
}

#[test]
fn shrinking_picker_keeps_the_recipient_and_first_paste() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let left = a.state.chat.current.clone();
    let right = "b".repeat(26);
    a.state.pin_side(right.clone());
    a.state.chat.split.loaded = true;
    *a.state.chat.drafts.text(&left) = "unsent".into();
    let draw = |a: &mut App, w, h, events| {
        let input = RawInput { screen_rect: Some(place(0., 0., w, h)), events, ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            a.workspace(ctx);
            a.popups(ctx);
        });
    };
    for _ in 0..8 { draw(&mut a, 1440., 1050., vec![]); }
    a.state.chat.extra.picker = Some(format!("draft/{right}"));
    for _ in 0..8 { draw(&mut a, 1440., 1050., vec![]); }
    for _ in 0..8 { draw(&mut a, 745., 520., vec![]); }
    let pos = rect(&ctx, "qa_emoji").center();
    draw(&mut a, 745., 520., vec![Event::PointerMoved(pos)]);
    for down in [true, false] { draw(&mut a, 745., 520., press(pos, down)); }
    draw(&mut a, 745., 520., vec![Event::Paste("next".into())]);
    assert_eq!(a.state.chat.drafts.get(&left), "unsent");
    assert!(a.state.chat.drafts.get(&right).contains("next"));
}

#[test]
fn split_avatar_preview_without_reads() {
    for classic in [false, true] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        a.dock.cfg.classic_nav = classic;
        let right = "b".repeat(26);
        let c = &mut a.state.chat;
        c.channels[1].total_msg_count = 3;
        c.channels[1].total_msg_count_root = 3;
        let before = c.members[&right].last_viewed_at;
        let f = |a: &mut App, events| {
            let _ = frame(&ctx, a, 1160., events);
        };
        for _ in 0..8 {
            f(&mut a, vec![])
        }
        let pt = rect(&ctx, "qa_channel").left_center() + vec2(if classic { 19. } else { 31. }, 0.);
        f(&mut a, press(pt, true));
        for _ in 0..32 {
            f(&mut a, vec![])
        }
        assert!(a.state.chat.peek.is_some(), "hold classic={classic}");
        f(&mut a, press(pt, false));
        for _ in 0..3 {
            f(&mut a, vec![])
        }
        let peek = a.state.chat.peek.as_ref().expect("survives mouse release");
        assert_eq!(peek.id, right);
        assert!(peek.posts.len() >= 3);
        assert_eq!(a.state.chat.current, "a".repeat(26));
        assert_eq!(a.state.chat.members[&right].last_viewed_at, before);
        assert!(!a.state.running("sidebar-read"));
        f(
            &mut a,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert!(a.state.chat.peek.is_none());
        for _ in 0..5 {
            f(&mut a, vec![])
        }
        for pressed in [true, false] {
            f(
                &mut a,
                vec![
                    Event::PointerMoved(pt),
                    Event::PointerButton {
                        pos: pt,
                        button: PointerButton::Secondary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            )
        }
        for _ in 0..4 {
            f(&mut a, vec![])
        }
        click_test(&ctx, &mut a, 1160., "qa_peek_entry");
        assert_eq!(a.state.chat.peek.as_ref().unwrap().id, right);
        assert_eq!(a.state.chat.current, "a".repeat(26));
    }
}
#[test]
fn split_handle_axes_and_header() {
    for (width, stack) in [(1280., false), (810., true)] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        let id = "b".repeat(26);
        a.state.pin_side(id.clone());
        a.state.chat.split.loaded = true;
        let f = |a: &mut App, e| {
            let _ = frame(&ctx, a, width, e);
        };
        for _ in 0..18 {
            f(&mut a, vec![])
        }
        let before = rect(&ctx, "qa_divide").center();
        let offset = if stack {
            vec2(0., -72.)
        } else {
            vec2(-72., 0.)
        };
        f(&mut a, press(before, true));
        for n in 1..=8 {
            f(
                &mut a,
                vec![Event::PointerMoved(before + offset * (n as f32 / 8.))],
            )
        }
        f(&mut a, press(before + offset, false));
        for _ in 0..5 {
            f(&mut a, vec![])
        }
        let after = rect(&ctx, "qa_divide").center();
        assert!(
            after.distance(before + offset) < 3.,
            "{stack} {before:?} -> {after:?}"
        );
        let l = rect(&ctx, "qa_main_scroll");
        let r = rect(&ctx, "qa_split_scroll");
        assert!(if stack {
            l.bottom() < r.top()
        } else {
            l.right() < r.left()
        });
        click_test(&ctx, &mut a, width, "qa_side_meet");
        let m = a.state.chat.extra.meeting.as_ref().unwrap();
        assert!(a.state.meeting_valid(m) && m.channel == id);
        assert_eq!(a.state.chat.current, "a".repeat(26));
        a.state.chat.extra.meeting = None;
        for _ in 0..3 {
            f(&mut a, vec![])
        }
        click_test(&ctx, &mut a, width, "qa_side_search");
        assert_eq!(a.state.chat.lookup.scope.as_deref(), Some(id.as_str()));
        assert_eq!(a.state.chat.current, "a".repeat(26));
    }
}
#[test]
fn split_preview_shot() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    a.state.chat.channels[1].last_post_at = a.state.chat.extra.cache[&"b".repeat(26)]
        .posts
        .last()
        .unwrap()
        .create_at;
    a.state.start_peek("b".repeat(26));
    if let Some(dir) = std::env::var_os("MF_SHOT_DIR") {
        capture(&ctx, &dir, "split-preview.png".into(), 1080, false, |ctx| {
            a.workspace(ctx)
        });
    }
}
#[test]
fn split_adaptive_message_menu() {
    for height in [380., 445., 540., 715.] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        let mut p = a.state.chat.feed.posts[0].clone();
        p.user_id = a.state.chat.me.id.clone();
        let mut act = None;
        for _ in 0..6 {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(place(0., 0., 840., height)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        feed::menu(
                            ui,
                            &a.state.chat,
                            "https://example.org",
                            &p,
                            a.lang,
                            &mut act,
                            &mut a.media,
                        );
                    });
                },
            );
        }
        let (r, size, compact) = ctx
            .data(|d| d.get_temp::<(Rect, Vec2, bool)>(Id::new("qa_menu_extent")))
            .unwrap();
        assert!(
            size.y <= r.height() + 1. && r.bottom() <= height,
            "{height} {r:?} {size:?} {compact}"
        );
    }
}

fn window_frame(ctx: &Context, app: &mut App, size: Vec2, events: Vec<Event>) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ctx| {
            ctx.style_mut(|v| v.animation_time = 0.);
            TopBottomPanel::top("test-services").exact_height(44.).show(ctx, |_| {});
            app.workspace(ctx);
        },
    )
}

#[test]
fn visual27_draft_picker_accepts_first_click_after_mouse_jump() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let key = a.state.chat.current.clone();
    a.state.chat.extra.picker = Some(format!("draft/{key}"));
    let paint = |a: &mut App, events| {
        ctx.run(
            RawInput {
                screen_rect: Some(place(0., 0., 990., 490.)),
                events,
                ..Default::default()
            },
            |ctx| a.popups(ctx),
        )
    };
    for _ in 0..8 {
        paint(&mut a, vec![Event::PointerMoved(pos2(900., 455.))]);
    }
    let out = paint(&mut a, vec![]);
    assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
        if t.galley.text() == "Эмодзи")));
    let face = rect(&ctx, "qa_emoji");
    for down in [true, false] {
        paint(&mut a, press(face.center(), down));
    }
    assert!(a.state.chat.extra.picker.is_none());
    assert!(!a.state.chat.drafts.get(&key).is_empty());
    assert!(a.state.chat.outbox.is_empty());
}

#[test]
fn visual27_first_frame_after_dpi_change_keeps_send_visible() {
    use crate::controller::{Delivery, Pending};
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    a.dock.cfg.interface_zoom = 125;
    a.dock.cfg.text_size = 20;
    a.state.pin_side("b".repeat(26));
    a.state.chat.split.loaded = true;
    for stack in [false, true] {
        ctx.data_mut(|d| d.insert_temp(Id::new(("split-ratio", stack)), 0.8f32));
    }
    for key in ["a".repeat(26), "b".repeat(26)] {
        a.state.chat.outbox.insert(
            key.clone(),
            Pending {
                key,
                root: String::new(),
                quote: None,
                text: "Неподтверждённое сообщение".into(),
                file: None,
                wire: String::new(),
                started: std::time::Instant::now(),
                state: Delivery::Recovered(true),
            },
        );
    }
    for (w, h, dpi) in [
        (1600., 930., 1.),
        (700., 510., 1.5),
        (1040., 710., 2.),
        (1270., 720., 1.25),
        (1536., 864., 1.75),
        (840., 540., 2.),
    ] {
        for _ in 0..6 {
            let mut raw = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    vec2(w, h) / ctx.zoom_factor(),
                )),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(dpi);
            ctx.data_mut(|d| d.remove::<Rect>(Id::new("qa_send_room")));
            let _ = ctx.run(raw, |ctx| {
                a.fit_window(ctx);
                TopBottomPanel::top("test-services")
                    .exact_height(44.)
                    .show(ctx, |_| {});
                a.workspace(ctx);
            });
            assert!(
                ctx.content_rect()
                    .expand(1.)
                    .contains_rect(rect(&ctx, "qa_send_room"))
            );
            assert_eq!(a.state.chat.outbox.len(), 2);
        }
    }
}

#[test]
fn visual27_small_lane_preserves_retry_and_composer() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    a.dock.cfg.text_size = 20;
    a.state.pin_side("b".repeat(26));
    a.state.chat.split.loaded = true;
    a.state.chat.history_failed = true;
    for key in ["a".repeat(26), "b".repeat(26)] {
        *a.state.chat.drafts.text(&key) = "Несколько строк\n".repeat(9);
    }
    let size = vec2(840., 540.);
    for _ in 0..10 {
        window_frame(&ctx, &mut a, size, vec![]);
    }
    assert!(a.state.tail_retry(false, false));
    let out = window_frame(&ctx, &mut a, size, vec![]);
    let count = out
        .shapes
        .iter()
        .filter(|s| {
            matches!(&s.shape, Shape::Text(t)
        if t.galley.text().contains("Догрузить сообщения")
           || t.galley.text().contains("История неполная"))
        })
        .count();
    assert_eq!(count, 1);
    assert!(rect(&ctx, "qa_main_scroll").height() >= 45.);
    let retry = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text().contains("Догрузить сообщения") => {
                Some(Rect::from_min_size(t.pos, t.galley.size()))
            }
            _ => None,
        })
        .expect("compact retry");
    assert!(!rect(&ctx, "qa_main_scroll").intersects(retry));
    assert!(ctx.content_rect().contains_rect(rect(&ctx, "qa_send_room")));
}

#[test]
fn visual27_thread_search_leaves_space_for_replies_after_error() {
    use crate::controller::{Delivery, Pending};
    for width in [650., 1040.] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        a.dock.cfg.text_size = 20;
        let c = &mut a.state.chat;
        let root = c.feed.posts[0].clone();
        let slot = crate::controller::slot(&c.current, &root.id);
        let mut reply = c.feed.posts[2].clone();
        reply.root_id = root.id.clone();
        c.panel = Panel::Thread(root.id.clone());
        c.results = vec![root.clone(), reply.clone()];
        c.extra.crt = true;
        c.thread_ui.received_page = true;
        c.thread_ui.search = true;
        c.drafts.1.insert(slot.clone(), reply.id);
        *c.drafts.text(&slot) = "Следующий ответ\n".repeat(9);
        let id = Id::new(("compose", &c.dm_scope, &slot));
        ctx.data_mut(|d| d.insert_temp(id.with("format"), true));
        c.outbox.insert(
            slot,
            Pending {
                key: "attempt".into(),
                root: root.id,
                quote: None,
                text: "Первый ответ".into(),
                file: None,
                wire: String::new(),
                started: std::time::Instant::now(),
                state: Delivery::Failed(matterflow::api::Error::Network),
            },
        );
        let size = vec2(width, 490.);
        for _ in 0..8 {
            window_frame(&ctx, &mut a, size, vec![]);
        }
        ctx.data_mut(|d| d.remove::<Rect>(Id::new("qa_replies_scroll")));
        let out = window_frame(&ctx, &mut a, size, vec![]);
        assert!(rect(&ctx, "qa_replies_scroll").height() >= 40.);
        assert!(
            ctx.content_rect()
                .contains_rect(rect(&ctx, "qa_send_reply"))
        );
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
            if t.galley.text() == "В черновик" && s.clip_rect.contains(t.pos))));
        a.state.chat.thread_ui.query = "нет-такой-строки".into();
        a.state.chat.thread_ui.limited = true;
        for failed in [false, true] {
            a.state.chat.thread_ui.failed = failed;
            ctx.data_mut(|d| d.remove::<Rect>(Id::new("qa_replies_scroll")));
            let out = window_frame(&ctx, &mut a, size, vec![]);
            assert!(rect(&ctx, "qa_replies_scroll").height() >= 45.);
            let status = if failed {
                "Сбой загрузки"
            } else {
                "Пока не найдено"
            };
            assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                if t.galley.text() == status && s.clip_rect.contains(t.pos))));
        }
    }
}

#[test]
fn split27_compact_add_opens_without_sending() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let id = "b".repeat(26);
    a.state.pin_side(id);
    a.state.chat.split.loaded = true;
    let size = vec2(990., 490.);
    ctx.data_mut(|d| d.insert_temp(Id::new(("split-ratio", false)), 0.80_f32));
    for _ in 0..6 {
        window_frame(&ctx, &mut a, size, vec![]);
    }
    let add = rect(&ctx, "qa_compact_add");
    assert!(Rect::from_min_size(Pos2::ZERO, size).contains_rect(add));
    for down in [true, false] {
        window_frame(&ctx, &mut a, size, press(add.center(), down));
    }
    assert!(Popup::is_any_open(&ctx));
    assert!(a.state.chat.outbox.is_empty());
}
#[test]
fn split_actual_context_menu_fits_with_copy_actions() {
    // A standalone CentralPanel misses the default 400-point Popup area limit.
    for size in [vec2(700., 510.), vec2(912., 580.), vec2(1440., 920.)] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        let c = &mut a.state.chat;
        c.teams.push(matterflow::model::Team {
            id: c.team.clone(),
            name: "project".into(),
            display_name: "Проект".into(),
        });
        let mut post = c.feed.posts[0].clone();
        post.user_id = c.me.id.clone();
        post.root_id = "v".repeat(26);
        post.metadata = Some(Metadata {
            files: Some(vec![FileInfo {
                id: "f".repeat(26),
                post_id: post.id.clone(),
                name: "Проект.pdf".into(),
                mime_type: "application/pdf".into(),
                size: 49152,
                ..Default::default()
            }]),
            ..Default::default()
        });
        c.extra.crt = false;
        c.feed = Default::default();
        c.feed.page(vec![post]);
        for _ in 0..6 {
            window_frame(&ctx, &mut a, size, vec![]);
        }
        let pos = rect(&ctx, "qa_my_post").center();
        for pressed in [true, false] {
            let click = Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Default::default(),
            };
            window_frame(&ctx, &mut a, size, vec![Event::PointerMoved(pos), click]);
        }
        for _ in 0..5 {
            window_frame(&ctx, &mut a, size, vec![]);
        }
        let (r, content, _) = ctx
            .data(|d| d.get_temp::<(Rect, Vec2, bool)>(Id::new("qa_menu_extent")))
            .expect("message popup");
        assert!(content.y <= r.height() + 1., "{size:?} {r:?} {content:?}");
        assert!(ctx.content_rect().contains_rect(r));
        assert!(a.state.chat.outbox.is_empty());
    }
}

#[test]
fn split_short_lane_keeps_last_line_visible() {
    for (size, quote) in [(vec2(700., 510.), false), (vec2(960., 600.), true)] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        a.state.pin_side("b".repeat(26));
        a.state.chat.split.loaded = true;
        let c = &mut a.state.chat;
        let id = Id::new(("compose", &c.dm_scope, &c.current));
        if quote {
            c.drafts.1.insert(c.current.clone(), c.feed.posts[0].id.clone());
            ctx.data_mut(|d| d.insert_temp(id.with("format"), true));
        }
        ctx.data_mut(|d| d.insert_temp(Id::new(("split-ratio", true)), 0.8_f32));
        for _ in 0..8 {
            window_frame(&ctx, &mut a, size, vec![]);
        }
        let out = window_frame(&ctx, &mut a, size, vec![]);
        let viewport = rect(&ctx, "qa_main_scroll");
        let body = &a.state.chat.feed.posts.last().unwrap().message;
        assert!(rect(&ctx, "qa_split_scroll").top() > viewport.bottom());
        assert!(out.shapes.iter().any(|s| {
            let Shape::Text(t) = &s.shape else { return false };
            t.galley.text() == body
                && viewport.intersect(s.clip_rect).expand(1.).contains_rect(
                    Rect::from_min_size(t.pos, t.galley.size()),
                )
        }), "{size:?} {viewport:?}");
    }
}

#[test]
fn split_short_window_keeps_formatting_actions() {
    let size = vec2(650., 490.);
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    a.dock.cfg.text_size = 20;
    a.state.pin_side("b".repeat(26));
    a.state.chat.split.loaded = true;
    let c = &mut a.state.chat;
    let ch = c.current.clone();
    c.drafts.1.insert(ch.clone(), c.feed.posts[0].id.clone());
    c.desk.preview = true;
    *c.drafts.text(&ch) = "План встречи\n".repeat(9) + "@";
    c.attached.insert(
        ch.clone(),
        vec![crate::controller::Attachment {
            selected: None,
            _lease: None,
            id: 7,
            path: "Проект.pdf".into(),
            image: None,
            uploaded: Some("u".repeat(26)),
        }],
    );
    let id = Id::new(("compose", &c.dm_scope, &ch));
    for _ in 0..8 {
        window_frame(&ctx, &mut a, size, vec![]);
    }
    let pos = ctx.data(|d| d.get_temp::<Rect>(id.with("qa-aa"))).unwrap().center();
    for down in [true, false] {
        window_frame(&ctx, &mut a, size, press(pos, down));
    }
    for _ in 0..8 {
        window_frame(&ctx, &mut a, size, vec![]);
    }
    let tool = id.with(("qa-tool", 0usize));
    ctx.data_mut(|d| d.remove::<Rect>(tool));
    window_frame(&ctx, &mut a, size, vec![]);
    let bold = ctx.data(|d| d.get_temp::<Rect>(tool)).expect("bold command");
    assert!(ctx.content_rect().contains_rect(bold));
    assert!(bold.top() >= rect(&ctx, "qa_main_scroll").bottom());
    assert_eq!(rect(&ctx, "qa_attachment").size(), vec2(190., 62.));
    assert!(ctx.content_rect().contains_rect(rect(&ctx, "qa_send_room")));
    assert!(a.state.chat.desk.preview && a.state.chat.drafts.get(&ch).ends_with('@'));
    assert!(a.state.chat.outbox.is_empty());
}

#[test]
fn narrow_thread_keeps_quote_close_and_replies_reachable() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    a.dock.cfg.text_size = 20;
    let c = &mut a.state.chat;
    let root = c.results[0].id.clone();
    let slot = crate::controller::slot(&c.current, &root);
    for p in &mut c.results {
        p.channel_id.clone_from(&c.current);
    }
    c.panel = Panel::Thread(root.clone());
    c.thread_ui.search = true;
    c.thread_ui.preview = true;
    c.drafts.1.insert(slot.clone(), root);
    *c.drafts.text(&slot) = "Текст\n".repeat(9) + "@";
    c.attached.insert(
        slot.clone(),
        vec![crate::controller::Attachment {
            selected: None,
            _lease: None,
            id: 8,
            path: "Файл.pdf".into(),
            image: None,
            uploaded: Some("f".repeat(26)),
        }],
    );
    let id = Id::new(("compose", &c.dm_scope, &slot));
    ctx.data_mut(|d| d.insert_temp(id.with("format"), true));
    let size = vec2(660., 495.);
    for _ in 0..10 {
        window_frame(&ctx, &mut a, size, vec![]);
    }
    let quote = rect(&ctx, "qa_thread_quote");
    let replies = rect(&ctx, "qa_replies_scroll");
    let file = rect(&ctx, "qa_attachment");
    assert!(quote.right() <= file.left() && (quote.top() - file.top()).abs() < 2.);
    assert!(file.bottom() <= rect(&ctx, "qa_reply").top());
    assert!(replies.height() >= 26. && replies.bottom() <= quote.top());
    assert!(rect(&ctx, "qa_thread_root").bottom() <= replies.top());
    assert!(ctx.content_rect().contains_rect(rect(&ctx, "qa_send_reply")));
    for down in [true, false] {
        let pos = quote.right_center() - vec2(16., 0.);
        window_frame(&ctx, &mut a, size, press(pos, down));
    }
    assert!(!a.state.chat.drafts.1.contains_key(&slot));
    assert!(a.state.chat.attached.contains_key(&slot));
    let root = a.state.chat.results[0].id.clone();
    a.state.chat.drafts.1.insert(slot.clone(), root);
    for _ in 0..4 {
        window_frame(&ctx, &mut a, size, vec![]);
    }
    let remove_file = rect(&ctx, "qa_attachment").right_top() + vec2(-13., 13.);
    for down in [true, false] {
        window_frame(&ctx, &mut a, size, press(remove_file, down));
    }
    assert!(!a.state.chat.attached.contains_key(&slot));
    assert!(a.state.chat.drafts.1.contains_key(&slot));
    assert!(a.state.chat.drafts.get(&slot).ends_with('@'));
}

#[test]
fn meeting_url_scrolls_between_origin_and_action() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    a.state.ask_meeting(false);
    let url = matterflow::api::ktalk::link(
        &format!("https://other.example.org/path?token={}", "a".repeat(4000)),
    ).unwrap();
    a.state.chat.extra.meeting.as_mut().unwrap().stage =
        crate::controller::meeting::Stage::Created(Some(url));
    for _ in 0..8 {
        window_frame(&ctx, &mut a, vec2(650., 490.), vec![]);
    }
    let origin = rect(&ctx, "qa_ktalk_origin");
    let url = rect(&ctx, "qa_ktalk_url");
    let open = rect(&ctx, "qa_ktalk_open");
    assert!(ctx.content_rect().shrink(6.).contains_rect(origin.union(open)));
    assert!(origin.bottom() <= url.top() && url.bottom() <= open.top());
}

#[test]
fn offline_active_row_keeps_cached_feed_in_both_lists() {
    for classic in [false, true] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        a.dock.cfg.classic_nav = classic;
        a.state.chat.online = false;
        ctx.data_mut(|d| d.insert_temp(Id::new("qa_name"), "project".to_owned()));
        for _ in 0..6 {
            let _ = frame(&ctx, &mut a, 1080., vec![]);
        }
        let before = a.state.chat.feed.posts.len();
        assert!(before > 0);
        click_test(&ctx, &mut a, 1080., "qa_channel");
        assert_eq!(a.state.chat.feed.posts.len(), before);
        assert!(!a.state.running("page"));
    }
}

#[test]
fn short_sign_in_shows_mfa_submit_and_error_together() {
    let ctx = Context::default();
    let mut a = App::new(&ctx, false);
    a.lang = Lang(false);
    a.state.form.site = Some(matterflow::api::Site {
        base: "https://chat.example.invalid".into(),
        version: "11.7".into(),
        password_allowed: true,
        public_oauth: false,
        terms: false,
    });
    a.state.form.mfa = true;
    a.state.error = Some(Error::LoginSso);
    let mut shown = [false; 3];
    for _ in 0..4 {
        let out = ctx.run(RawInput {
            screen_rect: Some(place(0., 0., 660., 490.)),
            ..Default::default()
        }, |ctx| {
            TopBottomPanel::top("tabs").exact_height(44.).show(ctx, |_| {});
            a.auth(ctx);
        });
        shown.fill(false);
        for shape in out.shapes {
            let Shape::Text(text) = shape.shape else { continue };
            let index = match text.galley.text() {
                "Код подтверждения" => 0,
                "Войти" => 1,
                v if v == a.lang.error(Error::LoginSso) => 2,
                _ => continue,
            };
            shown[index] = text.pos.y >= shape.clip_rect.top() - 1.
                && text.pos.y + text.galley.size().y <= shape.clip_rect.bottom() + 1.;
        }
    }
    assert_eq!(shown, [true; 3]);
}

#[test]
fn split_preview_retry_reserves_modal_margins() {
    for size in [vec2(650., 490.), vec2(700., 510.), vec2(810., 550.)] {
        let ctx = Context::default();
        let mut a = media26_fixture(&ctx, false);
        a.state.chat.peek.as_mut().unwrap().failed = true;
        for _ in 0..6 {
            window_frame(&ctx, &mut a, size, vec![]);
        }
        let bounds = rect(&ctx, "qa_peek_modal");
        assert!(ctx.content_rect().shrink(4.).contains_rect(bounds), "{size:?} {bounds:?}");
        assert!(bounds.contains_rect(rect(&ctx, "qa_peek_open")));
    }
}

#[test]
fn split_click_pin_restore_and_schedule() {
    for width in [810., 1280.] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        let id = "b".repeat(26);
        let left = "a".repeat(26);
        a.state.pin_side(id.clone());
        a.state.chat.split.loaded = true;
        let settle = |a: &mut App| {
            for _ in 0..15 {
                let _ = frame(&ctx, a, width, vec![]);
            }
        };
        settle(&mut a);
        click_test(&ctx, &mut a, width, "qa_channel");
        settle(&mut a);
        assert_eq!(a.state.chat.current, left);
        assert!(ctx.memory(|m| m.has_focus(Id::new(("compose", &a.state.chat.dm_scope, &id)))));
        *a.state.chat.drafts.text(&id) = "План".into();
        a.state.chat.plan(true, String::new(), id.clone());
        let plan = a.state.chat.desk.dialog.take().unwrap();
        assert_eq!(plan.post.channel_id, id);
        assert_eq!(plan.post.message, "План");
        click_test(&ctx, &mut a, width, "qa_side_pins");
        settle(&mut a);
        assert_eq!(a.state.chat.current, id);
        assert!(matches!(a.state.chat.panel, Panel::Pinned));
        a.state.dismiss();
        settle(&mut a);
        assert_eq!(a.state.chat.current, left);
        assert_eq!(a.state.chat.split.id, id);
        a.state.open(id.clone());
        settle(&mut a);
        click_test(&ctx, &mut a, width, "qa_split_return");
        assert_eq!(a.state.chat.current, left);
        assert_eq!(a.state.chat.split.id, id);
    }
}

fn media26_fixture(ctx: &Context, video: bool) -> App {
    ctx.data_mut(|d| d.insert_temp(Id::new("qa"), true));
    let mut a = fixture(ctx);
    let c = &mut a.state.chat;
    let ch = "b".repeat(26);
    let t = c.extra.cache.get_mut(&ch).unwrap();
    let last = t.posts.last_mut().unwrap();
    c.channels[1].last_post_at = last.create_at;
    let key = "f".repeat(26);
    let icon = "e".repeat(26);
    c.extra.emoji.push(Emoji {
        id: icon.clone(),
        name: "_demo_icon_".into(),
    });
    last.message = if video {
        "Проверка видео"
    } else {
        "Новый макет :_demo_icon_:"
    }
    .into();
    let mut files = vec![FileInfo {
        id: key.clone(),
        post_id: last.id.clone(),
        name: if video {
            "Демонстрация.mp4"
        } else {
            "Панорама.png"
        }
        .into(),
        mime_type: if video { "video/mp4" } else { "image/png" }.into(),
        width: 410,
        height: 192,
        size: 82012,
        ..Default::default()
    }];
    if !video {
        files.push(FileInfo {
            id: "d".repeat(26),
            post_id: last.id.clone(),
            name: "Спецификация.pdf".into(),
            size: 49152,
            mime_type: "application/pdf".into(),
            ..Default::default()
        })
    }
    last.metadata = Some(Metadata {
        files: Some(files),
        ..Default::default()
    });
    a.state.start_peek(ch);
    if !video {
        let mut photo = ColorImage::filled([410, 192], Color32::from_rgb(112, 162, 210));
        for y in 0..192 {
            for x in 0..410 {
                let u = x as f32 / 410.;
                let v = y as f32 / 192.;
                photo[(x, y)] = if v > 0.79 + 0.07 * (u * 11.).sin() {
                    Color32::from_rgb(30, 53, 85)
                } else if v > 0.66 + 0.1 * (u * 9.).sin() {
                    Color32::from_rgb(57, 92, 139)
                } else if (u - 0.66).hypot((v - 0.38) * 0.46) < 0.065 {
                    Color32::from_rgb(255, 235, 174)
                } else {
                    Color32::from_rgb((97. + 155. * v) as u8, (128. + 85. * v) as u8, 191)
                };
            }
        }
        a.media.fixture_image(ctx, MediaKey::Preview(key), photo);
    }
    let mut face = ColorImage::filled([32, 32], Color32::TRANSPARENT);
    for y in 0..32 {
        for x in 0..32 {
            let u = x as f32 - 15.5;
            let v = y as f32 - 15.5;
            if u.hypot(v) < 15. {
                face[(x, y)] = if (u.abs() - 5.).hypot(v + 3.) < 2.1
                    || (v > 3. && (u.hypot(v) - 8.).abs() < 1.2)
                {
                    Color32::BLACK
                } else {
                    Color32::GOLD
                }
            }
        }
    }
    a.media.fixture_image(ctx, MediaKey::Emoji(icon), face);
    a
}
#[test]
fn media26_preview_photo_and_document() {
    let ctx = Context::default();
    let mut a = media26_fixture(&ctx, false);
    let old = a.state.chat.current.clone();
    if let Some(dir) = std::env::var_os("MF_SHOT_DIR") {
        capture(&ctx, &dir, "media-preview.png".into(), 1030, false, |ctx| {
            a.workspace(ctx)
        });
    }
    for _ in 0..6 {
        let _ = frame(&ctx, &mut a, 1030., vec![]);
    }
    let photo = rect(&ctx, "qa_image");
    assert!(rect(&ctx, "qa_peek").contains(photo.center()));
    click_test(&ctx, &mut a, 1030., "qa_image");
    assert!(matches!(
        a.state.chat.extra.viewer_lane,
        Some(crate::controller::ViewerLane::Peek(_))
    ));
    assert_eq!(
        a.state.chat.extra.viewer.as_ref().unwrap().0[0].id,
        "f".repeat(26)
    );
    let _ = ctx.run(Default::default(), |ctx| a.photos(ctx));
    assert!(a.viewer.is_some());
    a.state.close_peek();
    let _ = ctx.run(Default::default(), |ctx| a.photos(ctx));
    assert!(a.viewer.is_none());
    assert_eq!(old, a.state.chat.current);
}
#[test]
fn media26_channel_targets() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let c = &mut a.state.chat;
    c.teams.push(Team {
        id: c.team.clone(),
        name: "example".into(),
        display_name: "Test".into(),
    });
    let mut ch = c.channels[1].clone();
    let base = "https://chat.example.invalid/mm/";
    for kind in ["O", "P", "D", "G"] {
        ch.kind = kind.into();
        let link = chats::channel_url(c, &ch, base);
        assert_eq!(
            link.as_deref(),
            matches!(kind, "O" | "P")
                .then_some("https://chat.example.invalid/mm/example/channels/design")
        );
    }
    ch.kind = "P".into();
    for invalid in ["../other", "a/b", "..", "x?leak", "x#z", ""] {
        ch.name = invalid.into();
        assert!(chats::channel_url(c, &ch, base).is_none());
    }
    ch.name = "design".into();
    ch.team_id = "other".into();
    assert!(chats::channel_url(c, &ch, base).is_none());
    let draw = |events| {
        ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    chats::leave_menu(ui, c, &c.channels[1], Lang(false), Some(base));
                });
            },
        )
    };
    let _ = draw(vec![]);
    let at = rect(&ctx, "qa_channel_copy").center();
    let _ = draw(press(at, true));
    let out = draw(press(at, false));
    assert!(out.platform_output.commands.iter().any(|cmd|matches!(cmd,OutputCommand::CopyText(t) if t=="https://chat.example.invalid/mm/example/channels/design")));
}

#[test]
fn media26_pinned_gallery() {
    let ctx = Context::default();
    let mut a = media26_fixture(&ctx, false);
    a.state.close_peek();
    let ch = "b".repeat(26);
    a.state.pin_side(ch.clone());
    a.state.chat.split.loaded = true;
    for _ in 0..22 {
        let _ = frame(&ctx, &mut a, 1280., vec![]);
    }
    assert!(rect(&ctx, "qa_split_scroll").contains(rect(&ctx, "qa_image").center()));
    click_test(&ctx, &mut a, 1280., "qa_image");
    assert!(matches!(
        a.state.chat.extra.viewer_lane,
        Some(crate::controller::ViewerLane::Pinned(_))
    ));
    let _ = ctx.run(Default::default(), |ctx| a.photos(ctx));
    assert!(a.viewer.is_some());
    assert_eq!(a.state.chat.current, "a".repeat(26));
}
#[test]
#[ignore = "requires AVPlayer on the main run loop and a local MP4"]
fn media26_preview_playback() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let ctx = Context::default();
    let mut a = media26_fixture(&ctx, true);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let dir = std::env::var_os("MF_VIDEO_QA").unwrap();
    let data = std::fs::read(std::path::Path::new(&dir).join("poster4k.mp4")).unwrap();
    let files = a
        .state
        .chat
        .peek
        .as_mut()
        .unwrap()
        .posts
        .last_mut()
        .unwrap()
        .metadata
        .as_mut()
        .unwrap()
        .files
        .as_mut()
        .unwrap();
    files[0].size = data.len() as i64;
    let base = format!("http://{}", listener.local_addr().unwrap());
    a.state.api = Some(matterflow::api::Api::new(&base).unwrap());
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = done.clone();
    let server = std::thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let start = std::time::Instant::now();
        let mut count = 0;
        while !stop.load(std::sync::atomic::Ordering::Relaxed)
            && start.elapsed() < Duration::from_secs(40)
        {
            let Ok((mut client, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(6));
                continue;
            };
            client.set_nonblocking(false).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut buf = [0; 4096];
            let n = client.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("GET "), "{req}");
            if req.starts_with("GET /api/v4/files/ffff") {
                write!(client,"HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",data.len()).unwrap();
                let _ = client.write_all(&data);
                count += 1;
            } else {
                let _ = write!(
                    client,
                    "HTTP/1.1 404 Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
        }
        count
    });
    let screen = std::env::var_os("MF_SHOT_DIR").unwrap();

    capture(
        &ctx,
        &screen,
        "media-video.png".into(),
        1040,
        false,
        |ctx| {
            a.media.poll(ctx, &a.state);
            a.video_overlay(ctx);
            a.workspace(ctx);

            std::thread::sleep(Duration::from_millis(55));
        },
    );
    assert!(a.media.has_cover(&"f".repeat(26)));
    click_test(&ctx, &mut a, 1040., "qa_preview_video");
    assert!(a.media.movie.is_some());
    for _ in 0..100 {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(place(0., 0., 1040., 715.)),
                ..Default::default()
            },
            |ctx| {
                a.media.poll(ctx, &a.state);
                a.video_overlay(ctx);
                a.workspace(ctx);
            },
        );
        if a.media.movie.as_ref().is_some_and(|m| m.ready_for_test()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(45));
    }
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(
        a.media.movie.as_ref().is_some_and(|m| m.ready_for_test()),
        "movie failed {:?} peek {}",
        a.media.movie.as_ref().map(|m| m.failed),
        a.state.chat.peek.is_some()
    );
    assert_eq!(a.state.chat.current, "a".repeat(26));
    assert!(a.state.chat.peek.is_some());
    assert!(server.join().unwrap() >= 1);
}

#[test]
fn open26_delayed_history_merges_removals_before_first_paint() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let id = "b".repeat(26);
    let uid = "u".repeat(26);
    let at = jiff::Timestamp::now().as_millisecond() - 300_000;
    a.state.chat.extra.cache.clear();
    a.state.chat.online = false;
    a.state.api = None;
    for i in 0..15 {
        a.state
            .chat
            .removals
            .record(matterflow::removals::Position {
                channel_id: id.clone(),
                id: format!("d{i:025}"),
                create_at: at + i * 10000,
                author: uid.clone(),
                ..Default::default()
            });
    }
    a.state.open(id.clone());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    a.state.api = Some(
        matterflow::api::Api::restore(
            &serde_json::from_value(
                serde_json::json!({"base":base,"user_id":"m".repeat(26),"token":"fixture"}),
            )
            .unwrap(),
        )
        .unwrap(),
    );
    a.state.page(false);
    server.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let mut socket = loop {
        if let Ok((stream, _)) = server.accept() {
            break stream;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut buf = [0; 4096];
    let n = socket.read(&mut buf).unwrap();
    assert!(
        String::from_utf8_lossy(&buf[..n])
            .starts_with(&format!("GET /api/v4/channels/{id}/posts?"))
    );
    let paint = |a: &mut App, time: f64| {
        let out = ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(place(0., 0., 800., 640.)),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| a.feed_view(ui, false));
            },
        );
        let mut lines = Vec::new();
        for shape in out.shapes {
            if let Shape::Text(t) = shape.shape {
                lines.push((t.pos.y, t.galley.text().to_owned()));
            }
        }
        lines.sort_by(|x, y| x.0.total_cmp(&y.0));
        lines
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
            .join("\n")
    };
    for time in [0., 0.07, 0.42, 1.7] {
        let lines = paint(&mut a, time);
        assert!(
            !lines.contains("Сообщение удалено"),
            "premature marker at {time}: {lines}"
        );
        assert_eq!(lines.contains("Загружаем"), time >= 0.42);
        assert!(!a.state.running("view"));
    }
    let middle = "c".repeat(26);
    a.state.chat.feed.upsert(Post {
        id: middle.clone(),
        channel_id: id.clone(),
        user_id: uid.clone(),
        create_at: at + 160000,
        message: "Событие".into(),
        ..Default::default()
    });
    let pending = paint(&mut a, 1.8);
    assert!(
        pending.contains("Загружаем")
            && !pending.contains("Событие")
            && !pending.contains("удалено")
    );
    let first = "f".repeat(26);
    let last = "l".repeat(26);
    let row = |key: &str, delta: i64, text: &str| serde_json::json!({"id":key,"channel_id":id,"user_id":uid,"create_at":at+delta,"message":text});
    let body =
        serde_json::json!({"order":[last,middle,first],"prev_post_id":"x".repeat(26),"posts":{
        (first.clone()):row(&first,135000,"Начало"),(last.clone()):row(&last,190000,"Конец"),
        (middle.clone()):row(&middle,160000,"Событие")}})
        .to_string();
    write!(socket,"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
    drop(socket);
    let start = Instant::now();
    while a.state.chat.loading {
        a.state.tick();
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    a.state.api = None;
    for time in [1.81, 1.89, 2.1] {
        let lines = paint(&mut a, time);
        assert!(!lines.contains("Загружаем"));
        assert_eq!(lines.matches("удалено").count(), 1, "{lines}");
        assert_eq!(lines.matches("Событие").count(), 1);
        let y = |s: &str| lines.find(s).unwrap_or_else(|| panic!("{s}: {lines}"));
        assert!(
            y("Начало") < y("удалено") && y("удалено") < y("Событие") && y("Событие") < y("Конец")
        );
    }
}

#[test]
fn open26_side_thread_cache_failure_and_empty_page() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let at = jiff::Timestamp::now().as_millisecond();
    let id = "b".repeat(26);
    let root = a.state.chat.feed.posts[0].id.clone();
    a.state.chat.feed.mark("reply", at, &root);
    a.state.chat.extra.cache.clear();
    a.state.pin_side(id.clone());
    a.state.side_page(false);
    a.state
        .chat
        .extra
        .cache
        .get_mut(&id)
        .unwrap()
        .mark("side", at, "");
    a.state.thread(root);
    assert!(a.state.running("panel") && a.state.running("split-page"));
    let render = |a: &mut App, thread: bool, side: bool, time: f64| {
        let out = ctx.run(
            RawInput {
                time: Some(time),
                screen_rect: Some(place(0., 0., 470., 530.)),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| a.feed_lane(ui, thread, side));
            },
        );
        out.shapes
            .into_iter()
            .filter_map(|s| {
                if let Shape::Text(t) = s.shape {
                    Some(t.galley.text().to_owned())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    for (thread, side) in [(true, false), (false, true)] {
        assert!(!render(&mut a, thread, side, 0.).contains("удалено"));
    }
    for (thread, side) in [(true, false), (false, true)] {
        let text = render(&mut a, thread, side, 1.);
        assert!(
            text.contains("Загружаем") && !text.contains("удалено"),
            "{text}"
        );
    }
    let c = &mut a.state.chat;
    c.feed = Default::default();
    c.feed.mark("old", at, "");
    c.history_failed = true;
    let err = render(&mut a, false, false, 2.);
    assert!(
        err.contains("Повторить") && !err.contains("удалено"),
        "{err}"
    );
    a.state.chat.history_failed = false;
    a.state.chat.feed.page(vec![]);
    let deleted = render(&mut a, false, false, 2.2);
    assert!(deleted.contains("удалено"), "{deleted}");
    a.state.chat.feed.page(vec![Post {
        id: "post".into(),
        create_at: at - 100,
        user_id: "u".repeat(26),
        channel_id: a.state.chat.current.clone(),
        message: "Из кэша".into(),
        ..Default::default()
    }]);
    a.state.chat.loading = true;
    for time in [2.4, 3.0] {
        let text = render(&mut a, false, false, time);
        assert!(
            text.contains("Из кэша") && text.contains("удалено") && !text.contains("Загружаем"),
            "{text}"
        );
    }
    // Changing only the page boundaries must invalidate the marker layout.
    a.state.chat.loading = false;
    a.state.chat.feed.mark("earlier", at - 200, "");
    a.state.chat.feed.before = Some("post".into());
    assert_eq!(
        render(&mut a, false, false, 3.2).matches("удалено").count(),
        1
    );
    a.state.chat.feed.before = None;
    assert_eq!(
        render(&mut a, false, false, 3.4).matches("удалено").count(),
        2
    );
    a.state.chat.extra.context = true;
    assert_eq!(
        render(&mut a, false, false, 3.6).matches("удалено").count(),
        1
    );
}
#[test]
fn open26_transition_shots() {
    let Some(dir) = std::env::var_os("MF_SHOT_DIR") else {
        return;
    };
    for ready in [false, true] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        let c = &mut a.state.chat;
        let items = std::mem::take(&mut c.feed.posts);
        c.feed = Default::default();
        c.just_opened = true;
        c.loading = true;
        c.feed.mark("del", items[0].create_at + 1000, "");
        let name = if ready {
            "open26-history.png"
        } else {
            "open26-wait.png"
        };
        capture(&ctx, &dir, name.into(), 1020, false, |ctx| {
            let c = &mut a.state.chat;
            if ready && c.loading && ctx.input(|i| i.time) > 0.20 {
                c.loading = false;
                c.feed.page(items.clone());
            }
            a.workspace(ctx);
        });
    }
}
