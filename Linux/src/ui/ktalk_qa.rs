use super::*;
use crate::controller::meeting::Stage;
use matterflow::api::ktalk::{PLUGIN, POST};

pub(super) fn fixture(ctx: &Context) -> App {
    let mut a = App::new(ctx, false);
    a.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
    let c = &mut a.state.chat;
    c.dm_scope = "fixture".into();
    c.me.id = "m".repeat(26);
    c.me.username = "demo".into();
    c.online = true;
    c.team = "z".repeat(26);
    c.current = "a".repeat(26);
    c.extra.plugins.push(PLUGIN.into());
    let now = jiff::Timestamp::now().as_millisecond();
    for (id, name) in [("a", "Команда проекта"), ("b", "Дизайн")] {
        let id = id.repeat(26);
        c.channels.push(Channel {
            id: id.clone(),
            kind: "O".into(),
            name: "project".into(),
            display_name: name.into(),
            team_id: c.team.clone(),
            last_root_post_at: now,
            last_post_at: now,
            ..Default::default()
        });
        c.members.insert(
            id.clone(),
            Membership {
                channel_id: id,
                ..Default::default()
            },
        );
    }
    let uid = "u".repeat(26);
    c.users.insert(
        uid.clone(),
        User {
            id: uid.clone(),
            username: "demo.user".into(),
            first_name: "Ирина".into(),
            last_name: "Примерова".into(),
            ..Default::default()
        },
    );
    let post = |id: &str, dt: i64, text: &str| Post {
        id: id.repeat(26),
        user_id: uid.clone(),
        channel_id: "a".repeat(26),
        create_at: now - dt,
        message: text.into(),
        ..Default::default()
    };
    let mut room = post("v", 40000, "");
    room.kind = POST.into();
    room.props = serde_json::json!({"meeting_link":"https://talk.example/weekly","meeting_topic":"Demo User Personal Meeting","meeting_personal":true,"meeting_id":"fake_user_5b632f50"});
    room.user_id = c.me.id.clone();
    let mut answer = post("w", 10000, "Уже подключаюсь");
    answer.user_id = uid.clone();
    c.extra.snippets.insert(c.current.clone(), answer.clone());
    c.feed.page(vec![
        post("q", 60000, "Давайте обсудим макеты на встрече."),
        room.clone(),
        answer,
    ]);
    let mut root = post("r", 80000, "Какой вариант оставим для главного экрана?");
    root.channel_id = "b".repeat(26);
    room.channel_id = root.channel_id.clone();
    room.root_id = root.id.clone();
    room.props["meeting_topic"] =
        "Обсуждение нового макета интерфейса для больших и маленьких экранов".into();
    c.results = vec![root, room];
    a
}

#[test]
fn ktalk_scope_and_cancellation() {
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let s = &mut a.state;
    s.chat.extra.plugins.clear();
    s.ask_meeting(false);
    assert!(s.chat.extra.meeting.is_none());
    s.chat.extra.plugins.push(PLUGIN.into());
    s.chat.panel = Panel::Thread("r".repeat(26));
    s.ask_meeting(true);
    let m = s.chat.extra.meeting.as_mut().unwrap();
    assert_eq!(m.channel, "b".repeat(26));
    assert_eq!(m.root, "r".repeat(26));
    assert!(!m.sound);
    m.stage = Stage::Pending;
    let valid = "https://talk.example/test";
    s.meeting_event("a".repeat(26), String::new(), valid.into());
    s.meeting_event(String::new(), String::new(), "file:///test".into());
    assert!(s.chat.extra.meeting.as_ref().unwrap().candidate.is_none());
    s.meeting_event(String::new(), String::new(), valid.into());
    assert_eq!(
        s.chat
            .extra
            .meeting
            .as_ref()
            .unwrap()
            .candidate
            .as_ref()
            .unwrap()
            .as_str(),
        valid
    );
    s.serial_session += 1;
    assert!(!s.meeting_valid(s.chat.extra.meeting.as_ref().unwrap()));
    s.chat.extra.meeting = None;
    s.ask_meeting(false);
    s.chat.current = "b".repeat(26);
    s.start_meeting();
    assert!(!s.running("ktalk"));
}

#[test]
fn ktalk_chat_thread_modal() {
    for (width, thread, light) in [(1050, false, false), (1140, true, true), (690, false, true)] {
        let ctx = Context::default();
        let mut a = fixture(&ctx);
        if thread {
            a.state.chat.panel = Panel::Thread("r".repeat(26));
            a.state.chat.extra.crt = true;
        }
        a.light = light;
        let folder = std::env::var_os("MF_SHOT_DIR");
        if let Some(dir) = &folder {
            capture(
                &ctx,
                dir,
                format!("ktalk-{width}.png"),
                width,
                light,
                |ctx| a.workspace(ctx),
            );
        }
        let render = |a: &mut App, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(place(0., 0., width as f32, 715.)),
                    events,
                    ..Default::default()
                },
                |ctx| a.workspace(ctx),
            )
        };
        for _ in 0..5 {
            let _ = render(&mut a, vec![]);
        }
        let out = render(&mut a, vec![]);
        assert!(
            out.shapes.iter().any(
                |s| matches!(&s.shape,Shape::Text(t) if t.galley.text().contains("Контур.Толк"))
            ),
            "{width}"
        );
        assert!(!out.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if ["fake_user","PMI","talk.example","Demo User Personal"].iter().any(|v|t.galley.text().contains(v)))));
        if width == 1050 {
            assert!(out.shapes.iter().any(
                |s| matches!(&s.shape,Shape::Text(t) if t.galley.text().contains("Личная встреча"))
            ));
            for (key, copy) in [("qa_copy_ktalk", true), ("qa_join_ktalk", false)] {
                let pos = ctx
                    .data(|d| d.get_temp::<Rect>(Id::new(key)))
                    .unwrap()
                    .center();
                let mut delivered = 0;
                for pressed in [true, false] {
                    let out = render(
                        &mut a,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                pressed,
                                button: PointerButton::Primary,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                    for cmd in out.platform_output.commands {
                        match cmd {
                            egui::OutputCommand::OpenUrl(u) => {
                                assert!(!copy);
                                assert_eq!(u.url, "https://talk.example/weekly");
                                delivered += 1
                            }
                            egui::OutputCommand::CopyText(v) => {
                                assert!(copy);
                                assert_eq!(v, "https://talk.example/weekly");
                                delivered += 1
                            }
                            _ => {}
                        }
                    }
                }
                assert_eq!(delivered, 1, "{key}");
            }
        }
        let id = if thread {
            "qa_ktalk_thread"
        } else {
            "qa_ktalk_chat"
        };
        let pos = ctx
            .data(|d| d.get_temp::<Rect>(Id::new(id)))
            .unwrap()
            .center();
        for pressed in [true, false] {
            let _ = render(
                &mut a,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        if width == 1050
            && let Some(dir) = &folder
        {
            let shot = Context::default();
            let mut other = fixture(&shot);
            other.state.ask_meeting(false);
            capture(&shot, dir, "ktalk-start.png".into(), width, light, |ctx| {
                other.workspace(ctx)
            });
        }
        if width == 1050
            && let Some(dir) = &folder
        {
            let shot = Context::default();
            let mut other = fixture(&shot);
            other.state.ask_meeting(false);
            other.state.chat.extra.meeting.as_mut().unwrap().sound = true;
            capture(&shot, dir, "ktalk-call.png".into(), width, light, |ctx| {
                other.workspace(ctx)
            });
        }
        let m = a.state.chat.extra.meeting.as_ref().unwrap();
        assert_eq!(!m.root.is_empty(), thread);
        assert!(matches!(m.stage, Stage::Confirm) && !m.sound && !a.state.running("ktalk"));
        for _ in 0..3 {
            let _ = render(&mut a, vec![]);
        }
        let toggle = ctx
            .data(|d| d.get_temp::<Rect>(Id::new("qa_ktalk_sound")))
            .unwrap()
            .center();
        for pressed in [true, false] {
            let _ = render(
                &mut a,
                vec![
                    Event::PointerMoved(toggle),
                    Event::PointerButton {
                        pos: toggle,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        let sound = render(&mut a, vec![]);
        assert!(a.state.chat.extra.meeting.as_ref().unwrap().sound);
        assert!(
            sound
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="Позвонить"))
        );
        assert!(!a.state.running("ktalk"));
        let _ = render(
            &mut a,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(a.state.chat.extra.meeting.is_none());
        assert!(!a.state.running("ktalk"));
    }
}
#[test]
fn ktalk_start_once_and_correlate_response() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let ctx = Context::default();
    let mut a = fixture(&ctx);
    let s = &mut a.state;
    s.api = Some(
        matterflow::api::Api::restore(
            &serde_json::from_value(
                serde_json::json!({"base":base,"user_id":"m".repeat(26),"token":"fixture"}),
            )
            .unwrap(),
        )
        .unwrap(),
    );
    s.chat.online = false;
    s.ask_meeting(false);
    assert!(!s.running("ktalk"));
    s.start_meeting();
    s.start_meeting();
    assert!(s.running("ktalk"));
    s.meeting_event(
        String::new(),
        String::new(),
        "https://talk.example/other".into(),
    );
    listener.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let mut posts = 0;
    while start.elapsed() < Duration::from_secs(5) {
        if let Ok((mut client, _)) = listener.accept() {
            client.set_nonblocking(false).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut buf = [0; 4096];
            let n = client.read(&mut buf).unwrap();
            if buf[..n].starts_with(b"POST /plugins/") {
                posts += 1;
                let data =
                    serde_json::json!({"meeting_url":"https://talk.example/result"}).to_string();
                write!(client,"HTTP/1.1 201 Created\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{data}",data.len()).unwrap();
            }
        }
        s.tick();
        if !s.running("ktalk") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(posts, 1);
    let m = s.chat.extra.meeting.as_ref().unwrap();
    assert!(
        matches!(&m.stage,Stage::Created(Some(url)) if url.as_str()=="https://talk.example/result")
    );
    s.start_meeting();
    assert!(!s.running("ktalk"));
}
