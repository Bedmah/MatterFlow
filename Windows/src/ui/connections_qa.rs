use super::*;
#[test]
#[ignore = "Windows WebView2 with a temporary profile and loopback HTML"]
fn offline_webview24() {
    use crate::ui::express::{Express, LAB, Phase};
    use std::{io::{Read, Write}, net::TcpListener, time::{Duration, Instant}};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let listener = TcpListener::bind("127.0.0.1:18073").unwrap();
    listener.set_nonblocking(true).unwrap();
    let ctx = Context::default();
    let class: Vec<_> = "STATIC\0".encode_utf16().collect();
    let parent = unsafe {
        CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPEDWINDOW, 0, 0, 740, 520,
            std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null())
    };
    assert!(!parent.is_null());
    let mut web = Express::new(true);
    web.root = std::env::temp_dir().join(format!("mf-web24-{}", std::process::id()));
    std::fs::create_dir(&web.root).unwrap();
    for cycle in 0..4 {
        let mut detached=None;
        web.start(&ctx, LAB, "", false, false);
        let mut geometry = None;
        let mut max = false;
        let began = Instant::now();
        let mut seen = false;
        let mut stage = 0;
        while began.elapsed() < Duration::from_secs(14) {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if let Ok((mut stream, _)) = listener.accept() {
                stream.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
                let mut buf = [0; 4096];
                if let Ok(n) = stream.read(&mut buf) {
                    seen |= buf[..n].starts_with(b"GET / ");
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>Offline</title>Test");
                }
            }
            web.pump(&ctx, parent, 0);
            if !web.active() { break; }
            web.place(parent, 32, true, (2..5).contains(&stage), &mut geometry, &mut max);
            if let Some(hwnd)=web.host() { detached=Some(hwnd); }
        if web.loaded && seen && web.shown {
                stage += 1;
                if stage == 8 { break; }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("WebView {cycle} {:?} stage={stage} {}", web.phase, web.stats());
        assert_eq!(stage, 8);
        assert!(web.host().is_none());
        assert_eq!(unsafe { IsWindow(detached.unwrap()) },0);
        assert!(geometry.is_some() && !web.detach_closed);
        web.stop(Phase::Off);
        assert!(!web.active() && !web.loaded && !web.shown && web.notices.is_empty());
    }
    unsafe { DestroyWindow(parent); }
}

#[test]
fn update22_menu() {
    for (width, light, compact) in [(1060, false, false), (720, true, true)] {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
        a.state.chat.dm_scope = "fixture".into();
        a.dock.cfg.mm = true;
        a.dock.cfg.strip = if compact { 2 } else { 0 };
        a.dock.page = Page::Mattermost;
        a.light = light;
        a.upgrade.fixture();
        let rect = |id: &str| ctx.data(|d| d.get_temp::<Rect>(Id::new(id)));
        if let Some(dir) = std::env::var_os("MF_SHOT_DIR") {
            capture(
                &ctx,
                &dir,
                format!("update-{width}.png"),
                width,
                light,
                |ctx| a.surface(ctx),
            );
        } else {
            for i in 0..8 {
                let mut events = vec![];
                if i == 2 || i == 3 {
                    let pos = rect("qa_upgrade").unwrap().center();
                    events.push(Event::PointerMoved(pos));
                    events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: i == 2,
                        modifiers: Default::default(),
                    });
                }
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(place(0., 0., width as f32, 715.)),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        IS_LIGHT.set(light);
                        palette(ctx, light);
                        a.surface(ctx)
                    },
                );
            }
        }
        let install = rect("qa_upgrade_install").expect("install button");
        let manual = rect("qa_upgrade_github").expect("GitHub button");
        assert!(
            manual.top() > install.bottom()
                && install.left() >= 0.
                && manual.right() <= width as f32,
            "{install:?} {manual:?}"
        );
    }
}
#[test]
fn connections_snapshot() {
    let Some(folder) = std::env::var_os("MF_SHOT_DIR") else {
        return;
    };
    for (section, width, light) in [
        (0, 1090, false),
        (6, 920, false),
        (6, 525, true),
        (7, 880, true),
    ] {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
        a.state.chat.dm_scope = "fixture".into();
        a.state.chat.me.id = "x".repeat(26);
        a.state.chat.me.username = "demo".into();
        a.dock.cfg.mm = true;
        a.dock.page = Page::Settings;
        a.dock.settings_section = section;
        capture(
            &ctx,
            &folder,
            format!("connections-{section}-{width}.png"),
            width,
            light,
            |ctx| a.service_settings(ctx),
        );
    }
}

#[test]
fn sidebar22_preview_and_room_headers() {
    let folder = std::env::var_os("MF_SHOT_DIR");
    for (kind, topic, light, classic) in [
        ("G", "", false, false),
        (
            "O",
            "[План проекта](https://example.invalid) · Обсуждение задач",
            true,
            false,
        ),
        ("P", "", true, true),
    ] {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
        a.dock.cfg.classic_nav = classic;
        a.light = light;
        let c = &mut a.state.chat;
        c.dm_scope = "fixture".into();
        c.me.id = "x".repeat(26);
        c.me.username = "demo".into();
        c.online = true;
        c.team = "z".repeat(26);
        let now = jiff::Timestamp::now().as_millisecond();
        for (i, (label, message)) in [
            ("Анна", "Хорошо, спасибо!"),
            ("Никита", "Пришлю вечером"),
            ("Мария", "Завтра в 10:00"),
            ("Команда проекта", "Встреча в пятницу"),
        ]
        .into_iter()
        .enumerate()
        {
            let id = char::from(b'a' + i as u8).to_string().repeat(26);
            let uid = char::from(b'f' + i as u8).to_string().repeat(26);
            let who = User {
                id: uid.clone(),
                username: format!("demo{i}"),
                first_name: if i == 3 { "Лев" } else { label }.into(),
                ..Default::default()
            };
            c.users.insert(uid.clone(), who);
            let own = i < 2;
            let at = now - i as i64 * 60_000;
            let mut p = Post {
                id: char::from(b'p' + i as u8).to_string().repeat(26),
                channel_id: id.clone(),
                message: message.into(),
                user_id: if own { c.me.id.clone() } else { uid.clone() },
                create_at: at,
                ..Default::default()
            };
            if i == 0 {
                p.metadata = Some(Metadata {
                    acknowledgements: Some(vec![matterflow::peer_progress::Ack {
                        user_id: uid.clone(),
                        post_id: p.id.clone(),
                        channel_id: id.clone(),
                        acknowledged_at: at,
                    }]),
                    ..Default::default()
                })
            }
            c.channels.push(Channel {
                id: id.clone(),
                kind: if i < 3 { "D" } else { kind }.into(),
                name: format!("{}__{}", c.me.id, uid),
                display_name: label.into(),
                team_id: c.team.clone(),
                header: if i == 3 { topic } else { "" }.into(),
                last_post_at: at,
                last_root_post_at: at,
                ..Default::default()
            });
            c.members.insert(
                id.clone(),
                Membership {
                    channel_id: id.clone(),
                    ..Default::default()
                },
            );
            c.extra.snippets.insert(id.clone(), p.clone());
            if i == 3 {
                c.room_stats
                    .insert(id.clone(), (4, Some(0), std::time::Instant::now()));
                c.current = id;
                c.feed.page(vec![p]);
            }
        }
        let mut draw = |ctx: &Context| a.workspace(ctx);
        if let Some(dir) = &folder {
            capture(
                &ctx,
                dir,
                format!("chats-{kind}.png"),
                1050,
                light,
                &mut draw,
            );
        }
        let out = ctx.run(
            RawInput {
                screen_rect: Some(place(0., 0., 1050., 715.)),
                ..Default::default()
            },
            |ctx| draw(ctx),
        );
        let has = |value: &str| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text().contains(value)))
        };
        assert!(!has("На связи") && !has("Connected"));
        assert!(has("Команда проекта"));
        if !topic.is_empty() {
            assert!(has("План проекта"))
        }
    }
}

#[test]
fn events22_second_express_form() {
    for width in [520., 1090.] {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.dock.page = Page::Settings;
        a.dock.webs.get_mut(&Page::Express).unwrap().root.clear();
        let draw = |a: &mut App, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(place(0., 0., width, 715.)),
                    events,
                    ..Default::default()
                },
                |ctx| a.service_settings(ctx),
            );
        };
        let click = |a: &mut App, key: &'static str| {
            for _ in 0..3 {
                draw(a, vec![])
            }
            let pos = ctx
                .data(|d| d.get_temp::<Rect>(Id::new(key)))
                .unwrap_or_else(|| panic!("{key}"))
                .center();
            assert!(pos.y < 715. && pos.x < width, "{key} {pos:?}");
            for pressed in [true, false] {
                draw(
                    a,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                )
            }
        };
        click(&mut a, "qa_add_service");
        click(&mut a, "qa_create_web");
        assert!(a.dock.adding);
        assert_eq!(a.dock.edit.as_ref().unwrap().name, "eXpress 2");
        assert_eq!(a.dock.edit.as_ref().unwrap().url, express::LAB);
        click(&mut a, "qa_save_instance");
        assert_eq!(a.dock.cfg.accounts.len(), 2, "{width} {:?}", a.dock.error);
        assert_ne!(a.dock.cfg.accounts[0].id, a.dock.cfg.accounts[1].id);
    }
    if let Some(dir) = std::env::var_os("MF_SHOT_DIR") {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.dock.page = Page::Settings;
        a.dock.settings_section = 1;
        a.dock.details = true;
        a.dock.adding = true;
        let mut draft = Account::fresh(true);
        draft.name = a.dock.next_express_name();
        a.dock.edit = Some(draft);
        capture(&ctx, &dir, "express.png".into(), 1090, false, |ctx| {
            a.service_settings(ctx)
        });
    }
}

#[test]
fn events22_selected_check_tooltip() {
    for (light, graphite) in [(false, false), (true, false), (false, true)] {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
        a.light = light;
        a.dock.cfg.graphite = graphite;
        graphite::replace(graphite.then_some(5));
        let c = &mut a.state.chat;
        c.dm_scope = "fixture".into();
        c.me.id = "x".repeat(26);
        c.me.username = "demo".into();
        c.team = "z".repeat(26);
        c.online = true;
        let id = "d".repeat(26);
        let uid = "u".repeat(26);
        let now = jiff::Timestamp::now().as_millisecond();
        c.users.insert(
            uid.clone(),
            User {
                id: uid.clone(),
                username: "demo2".into(),
                first_name: "Собеседник".into(),
                ..Default::default()
            },
        );
        let mut p = Post {
            id: "p".repeat(26),
            user_id: c.me.id.clone(),
            channel_id: id.clone(),
            message: "До встречи!".into(),
            create_at: now,
            ..Default::default()
        };
        p.metadata = Some(Metadata {
            acknowledgements: Some(vec![matterflow::peer_progress::Ack {
                user_id: uid.clone(),
                post_id: p.id.clone(),
                channel_id: id.clone(),
                acknowledged_at: now,
            }]),
            ..Default::default()
        });
        c.channels.push(Channel {
            id: id.clone(),
            kind: "D".into(),
            name: format!("{}__{}", c.me.id, uid),
            team_id: c.team.clone(),
            last_post_at: now,
            last_root_post_at: now,
            ..Default::default()
        });
        c.members.insert(
            id.clone(),
            Membership {
                channel_id: id.clone(),
                ..Default::default()
            },
        );
        c.current = id;
        c.feed.page(vec![p]);
        if let Some(dir) = std::env::var_os("MF_SHOT_DIR") {
            capture(
                &ctx,
                &dir,
                format!(
                    "ticks-{}.png",
                    if graphite {
                        "graphite"
                    } else if light {
                        "light"
                    } else {
                        "dark"
                    }
                ),
                980,
                light,
                |ctx| a.workspace(ctx),
            );
        }
        let mut found = false;
        for i in 0..8 {
            let at = ctx
                .data(|d| d.get_temp::<Rect>(Id::new("qa_read_mark")))
                .map(|r| r.center());
            let out = ctx.run(
                RawInput {
                    time: Some(10. + i as f64),
                    events: at
                        .filter(|_| i == 1)
                        .map_or_else(Vec::new, |p| vec![Event::PointerMoved(p)]),
                    screen_rect: Some(place(0., 0., 980., 715.)),
                    ..Default::default()
                },
                |ctx| a.workspace(ctx),
            );
            for shape in out.shapes {
                if let Shape::Text(t) = shape.shape
                    && t.galley.text() == "Прочитано"
                {
                    let pos = at.unwrap();
                    assert!(
                        (pos.x - t.pos.x).abs() < 95. && (pos.y - t.pos.y).abs() < 46.,
                        "{pos:?} {:?}",
                        t.pos
                    );
                    found = true;
                }
            }
        }
        graphite::replace(None);
        assert!(found, "no tooltip");
    }
}
#[test]
fn graphite22_preview() {
    let Some(dir) = std::env::var_os("MF_SHOT_DIR") else {
        return;
    };
    let overlay=std::env::var_os("MF_QA_OVERLAY").is_some();
    for (name, page, tone, classic, width) in [
        ("graphite", 0, Some(5), false, 1100),
        ("graphite-settings", 2, Some(5), false, 990),
        ("graphite-wallpaper", 13, Some(2), false, 940),
        ("wallpaper-classic", 0, None, true, 970),
    ] {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        let base=if overlay{"https://127.0.0.1:1"}else{"http://127.0.0.1:1"};
        a.state.api = Some(matterflow::api::Api::new(base).unwrap());
        a.state.foreground = false;
        a.dock.cfg.graphite = tone.is_some();
        a.dock.cfg.graphite_tone = tone.unwrap_or(5);
        a.dock.cfg.classic = classic;
        let c = &mut a.state.chat;
        c.dm_scope = "fixture".into();
        c.me.id = "x".repeat(26);
        if overlay {c.dm_scope=crate::controller::conversation::scope(base,&c.me.id);}
        c.me.username = "demo".into();
        c.me.first_name = "Демо".into();
        c.users.insert(c.me.id.clone(), c.me.clone());
        c.online = true;
        c.team = "z".repeat(26);
        let now = jiff::Timestamp::now().as_millisecond();
        for (i, title) in ["Дизайн", "Новости", "Разработка", "Обсуждения"]
            .into_iter()
            .enumerate()
        {
            let id = char::from(b'a' + i as u8).to_string().repeat(26);
            let uid = char::from(b'h' + i as u8).to_string().repeat(26);
            c.users.insert(
                uid.clone(),
                User {
                    id: uid.clone(),
                    username: format!("demo{i}"),
                    first_name: "Вера".into(),
                    ..Default::default()
                },
            );
            let last = now - i as i64 * 600000;
            c.channels.push(Channel {
                id: id.clone(),
                kind: "O".into(),
                team_id: c.team.clone(),
                name: format!("channel{i}"),
                display_name: title.into(),
                last_post_at: last,
                last_root_post_at: last,
                ..Default::default()
            });
            c.members.insert(
                id.clone(),
                Membership {
                    channel_id: id.clone(),
                    ..Default::default()
                },
            );
            let mut messages = vec![];
            for (j, text) in [
                "Посмотрим макеты вместе?",
                "Да, во сколько встречаемся?",
                "Предлагаю в 11:00. [План встречи](https://example.invalid/plan)",
                "Договорились!",
            ]
            .into_iter()
            .enumerate()
            {
                messages.push(Post {
                    id: char::from(b'p' + (i * 4 + j) as u8).to_string().repeat(26),
                    user_id: if j % 2 == 0 {
                        uid.clone()
                    } else {
                        c.me.id.clone()
                    },
                    channel_id: id.clone(),
                    message: text.into(),
                    create_at: last - (3 - j) as i64 * 60000,
                    ..Default::default()
                });
            }
            c.extra.snippets.insert(id.clone(), messages[3 - i].clone());
            if i == 0 {
                c.current = id;
                c.feed.page(messages);
            }
        }
        if page != 0 {
            c.panel = Panel::Settings;
            a.settings_page = page;
        }
        let key = wallpaper::scope(&a.state, false);
        if !overlay {a.dock.cfg.wallpapers.insert(key,serde_json::from_value(serde_json::json!({"fill":"Gradient","pattern":4,"start":[33,26,40],"end":[30,27,48],"manual":true,"opacity":17,"scale":90,"shade":20,"photo":null})).unwrap());
        }
        graphite::replace(tone);
        capture(&ctx, &dir, format!("{name}.png"), width, false, |ctx| {
            a.workspace(ctx);
            if overlay {std::thread::sleep(std::time::Duration::from_millis(115));}
            if page != 0 {
                a.preferences(ctx);
            }
        });
        if overlay && page==13 {assert!(ctx.data(|d|d.get_temp::<Rect>(Id::new("qa_local_mask"))).is_some());}
        graphite::replace(None);
    }
}

#[test]
#[ignore="renders an offline sequence into MF_SHOT_DIR"]
fn motion22_preview(){
    use std::time::Instant;
    let ctx=Context::default();
    let mut a=App::new(&ctx,false);
    let c=&mut a.state.chat;
    c.current="a".repeat(26);
    c.me.id="m".repeat(26);
    c.dm_scope="fixture".into();
    c.online=true;
    let uid="u".repeat(26);
    c.users.insert(uid.clone(),User{id:uid.clone(),username:"demo".into(),first_name:"Вера".into(),..Default::default()});
    c.channels.push(Channel{id:c.current.clone(),kind:"O".into(),display_name:"Дизайн".into(),..Default::default()});
    let now=jiff::Timestamp::now().as_millisecond();
    let ch=c.current.clone();
    let item=|n:i64,author:&str,msg:&str|Post{id:format!("p{n}"),channel_id:ch.clone(),user_id:author.to_owned(),message:msg.into(),create_at:now+n*1000,..Default::default()};
    c.feed.upsert(item(1,&uid,"Когда можем посмотреть макеты?"));
    let me=c.me.id.clone();
    c.feed.upsert(item(2,&me,"В первой половине дня. А тебе когда удобно?"));
    c.feed.upsert(item(3,&uid,"У меня свободно с одиннадцати до двенадцати."));
    let long="Тогда давай в одиннадцать. Покажу обновлённый макет и расскажу, как устроена навигация.";
    let mut frame=0u32;
    let dir=std::env::var_os("MF_SHOT_DIR").unwrap();
    capture(&ctx,&dir,"motion22".into(),640,false,|ctx|{
        let i=(ctx.input(|v|v.time)*30.).round() as u32;
        ctx.style_mut(|s|s.animation_time=0.125);
        if i!=frame {
            frame=i;
            let c=&mut a.state.chat;
            if i==3{*c.drafts.text(&ch)="Тогда давай в одиннадцать.".into();}
            if i==16{*c.drafts.text(&ch)=long.into();}
            if i==29{c.drafts.text(&ch).push_str("\nСсылку на встречу отправлю чуть позже.");}
            if i==43 {
                let text=std::mem::take(c.drafts.text(&ch));
                let mut p=item(4,&me,&text);
                p.pending_post_id="sent".into();
                c.outbox.insert(ch.clone(),crate::controller::Pending{key:"sent".into(),started:Instant::now(),file:None,quote:None,wire:text.clone(),text,root:String::new(),state:crate::controller::Delivery::Sending});
                a.state.qa_post(&p,true);
                assert!(a.state.chat.arrival_motion[0].is_some());
            }
            if (59..=78).contains(&i){a.state.chat.extra.typing.insert(uid.clone(),(Instant::now()-Duration::from_secs_f32((i-59) as f32/30.),String::new()));}
            if i==78 {
                a.state.qa_post(&item(5,&uid,"Отлично, до встречи!"),false);
                assert_eq!(a.state.chat.arrival_motion[0].as_ref().unwrap().0,"p5");
            }
        }
        if let Some((id,t))=&mut a.state.chat.arrival_motion[0] {
            *t=Instant::now()-Duration::from_secs_f32((i-if id=="p4"{43}else{78})as f32/30.);
        }
        a.composer(ctx);
        CentralPanel::default().show(ctx,|ui|a.feed(ui));
    });
}
#[test]
#[ignore="uses an isolated Windows decoder, synthetic video and HTTP loopback"]
fn cover22_card(){
    use std::{io::{Read,Write},net::TcpListener};
    let dir=std::env::var_os("MF_SHOT_DIR").unwrap();
    let data=std::fs::read(std::path::Path::new(&std::env::var_os("MF_VIDEO_QA").unwrap()).join("poster4k.mp4")).unwrap();
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let base=format!("http://{}",listener.local_addr().unwrap());
    let ctx=Context::default();
    let mut a=App::new(&ctx,false);
    a.state.api=Some(matterflow::api::Api::new(&base).unwrap());
    let c=&mut a.state.chat;
    c.current="a".repeat(26);
    c.me.id="m".repeat(26);
    c.dm_scope="fixture".into();
    c.channels.push(Channel{id:c.current.clone(),kind:"O".into(),..Default::default()});
    let id="f".repeat(26);
    let clip=FileInfo{id:id.clone(),size:data.len() as i64,name:"Цветовые полосы 4K.mp4".into(),mime_type:"video/mp4".into(),..Default::default()};
    c.feed.upsert(Post{id:"p1".into(),channel_id:c.current.clone(),user_id:c.me.id.clone(),create_at:jiff::Timestamp::now().as_millisecond(),message:"Проверка цвета".into(),metadata:Some(Metadata{files:Some(vec![clip]),..Default::default()}),..Default::default()});
    let job=std::thread::spawn(move||{
        listener.set_nonblocking(true).unwrap();
        let start=std::time::Instant::now();
        let mut sent=false;
        while start.elapsed()<Duration::from_secs(3){
            let Ok((mut client,_))=listener.accept()else{std::thread::sleep(Duration::from_millis(10));continue};
            client.set_nonblocking(false).unwrap();
            client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut buf=[0;4096];let n=client.read(&mut buf).unwrap();
            let req=String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("GET /api/v4/files/ffff")&&!sent);
            assert!(start.elapsed()>=Duration::from_millis(200));
            write!(client,"HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",data.len()).unwrap();
            client.write_all(&data).unwrap();
            sent=true;
        }
        assert!(sent);
    });
    capture(&ctx,&dir,"cover22.png".into(),640,false,|ctx|{
        a.media.poll(ctx,&a.state);
        a.composer(ctx);
        CentralPanel::default().show(ctx,|ui|a.feed(ui));
        assert!(a.media.movie.is_none());
        std::thread::sleep(Duration::from_millis(55));
    });
    job.join().unwrap();
    assert!(a.media.has_cover(&id));
    a.state.chat.extra.generation+=1;
    a.media.poll(&ctx,&a.state);
    assert!(!a.media.has_cover(&id));
}
#[test]
#[ignore = "renders synthetic scroll navigation to MF_SHOT_DIR"]
fn scroll22_preview() {
    use std::time::Instant;
    let ctx = Context::default();
    let mut a = App::new(&ctx, false);
    a.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
    a.state.foreground = false;
    let c = &mut a.state.chat;
    c.dm_scope = "fixture".into();
    c.me.id = "x".repeat(26);
    c.me.username = "demo".into();
    c.me.first_name = "Лев".into();
    c.users.insert(c.me.id.clone(), c.me.clone());
    c.online = true;
    c.team = "z".repeat(26);
    let uid = "h".repeat(26);
    c.users.insert(
        uid.clone(),
        User {
            id: uid.clone(),
            username: "vera".into(),
            first_name: "Вера".into(),
            ..Default::default()
        },
    );
    let now = jiff::Timestamp::now().as_millisecond();
    for (i, (title, preview)) in [
        ("Дизайн", "Когда покажем макеты?"),
        ("Объявления", "В пятницу встречаемся в студии"),
        ("Фотографии", "Выложила снимки"),
        ("Книжный клуб", "Кто что читает?"),
        ("Идеи", "У меня есть предложение"),
        ("Спорт", "Сбор в девять у входа"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = char::from(b'a' + i as u8).to_string().repeat(26);
        let at = now - i as i64 * 600000;
        let unread = if i == 1 || i == 4 { 2 } else { 0 };
        c.channels.push(Channel {
            id: id.clone(),
            kind: "O".into(),
            team_id: c.team.clone(),
            name: format!("room{i}"),
            display_name: title.into(),
            last_post_at: at,
            last_root_post_at: at,
            total_msg_count: unread,
            total_msg_count_root: unread,
            ..Default::default()
        });
        c.members.insert(
            id.clone(),
            Membership {
                channel_id: id.clone(),
                ..Default::default()
            },
        );
        c.extra.snippets.insert(
            id.clone(),
            Post {
                id: format!("demo{i}"),
                channel_id: id.clone(),
                user_id: uid.clone(),
                message: preview.into(),
                create_at: at,
                ..Default::default()
            },
        );
        if i == 0 {
            c.current = id;
        }
    }
    let ch = c.current.clone();
    let me = c.me.id.clone();
    let mut rows = Vec::new();
    for (j, text) in [
        "Доброе утро!",
        "Привет! Как идёт работа?",
        "Я закончила первый вариант.",
        "Хочешь посмотреть?",
        "Да, давай.",
        "На первом экране будет вся коллекция.",
        "А что дальше?",
        "Затем откроется подборка.",
        "Есть фотографии для обложки?",
        "Да, прислала вчера.",
        "Нашла, спасибо!",
        "Как тебе вариант с морем?",
        "Мне нравится, очень спокойно.",
        "Можно добавить немного света.",
        "Отличная идея.",
        "Посмотри ещё на шрифт заголовка.",
        "Я бы немного уменьшил его.",
        "Попробую. А как тебе цвет?",
        "Хорошо сочетается с фотографией.",
        "@demo посмотри на второй разворот",
        "Мне нравится композиция.",
        "Добавить туда ещё один кадр?",
        "Думаю, достаточно одного.",
        "Хорошо, оставлю так.",
        "Покажем команде?",
        "Да, в первой половине дня.",
        "Завтра все будут на месте.",
        "Тогда договорились!",
        "Я подготовлю презентацию.",
        "Когда покажем макеты?",
    ]
    .into_iter()
    .enumerate()
    {
        rows.push(Post {
            id: format!("p{j}"),
            channel_id: ch.clone(),
            user_id: if j % 2 == 1 || j == 28 {
                uid.clone()
            } else {
                me.clone()
            },
            message: text.into(),
            create_at: now - (29 - j as i64) * 60_000,
            ..Default::default()
        });
    }
    for (room, texts) in [
        (
            "c",
            [
                "Привет! Нашла кадры из поездки.",
                "Сколько снимков получилось?",
                "Восемь. Добавила несколько панорам.",
                "Здорово!",
                "Выложила снимки",
            ],
        ),
        (
            "f",
            [
                "Завтра на пробежку?",
                "Обязательно!",
                "Как насчёт парка?",
                "Отличный маршрут.",
                "Сбор в девять у входа",
            ],
        ),
    ] {
        let id = room.repeat(26);
        let page = texts
            .into_iter()
            .enumerate()
            .map(|(i, text)| Post {
                id: format!("{room}{i}"),
                channel_id: id.clone(),
                create_at: now - (5 - i as i64) * 60_000,
                user_id: if i % 2 == 0 { uid.clone() } else { me.clone() },
                message: text.into(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        c.extra.cache.entry(id).or_default().page(page);
    }
    c.navigator.qa_targets(&rows[10], &rows[19]);
    c.feed.page(rows);
    let dir = std::env::var_os("MF_SHOT_DIR").unwrap();
    let mut prev = 0;
    capture(&ctx, &dir, "scroll22".into(), 1000, false, |ctx| {
        let i = (ctx.input(|v| v.time) * 30.).round() as u32;
        ctx.style_mut(|s| s.animation_time = 0.125);
        if i != prev {
            prev = i;
            let c = &mut a.state.chat;
            if i >= 165 {
                let name = if i < 190 {
                    "room2"
                } else if i < 215 {
                    "room5"
                } else {
                    "room0"
                };
                ctx.data_mut(|d| d.insert_temp(Id::new("qa_name"), name.to_owned()));
                c.loading = false;
            }
            if i == 85 {
                *c.drafts.text(&ch) = "Давай в одиннадцать!".into();
            }
            if i == 98 {
                let text = std::mem::take(c.drafts.text(&ch));
                let p = Post {
                    id: "p30".into(),
                    channel_id: ch.clone(),
                    user_id: me.clone(),
                    message: text.clone(),
                    create_at: now + 1000,
                    pending_post_id: "sent".into(),
                    ..Default::default()
                };
                c.outbox.insert(
                    ch.clone(),
                    crate::controller::Pending {
                        key: "sent".into(),
                        started: Instant::now(),
                        file: None,
                        quote: None,
                        wire: text.clone(),
                        text,
                        root: String::new(),
                        state: crate::controller::Delivery::Sending,
                    },
                );
                a.state.qa_post(&p, true);
            }
        }
        a.workspace(ctx);
        if matches!(i, 180 | 205 | 230) {
            assert_eq!(
                a.state.chat.current,
                match i {
                    180 => "c",
                    205 => "f",
                    _ => "a",
                }
                .repeat(26)
            );
        }
    });
}
#[test]
#[ignore = "render synthetic delayed history to MF_SHOT_DIR"]
fn loading22_preview() {
    let dir = std::env::var_os("MF_SHOT_DIR").unwrap();
    let ctx = Context::default();
    let mut a = App::new(&ctx, false);
    a.state.api = Some(matterflow::api::Api::new("http://127.0.0.1:1").unwrap());
    a.state.foreground = false;
    let c = &mut a.state.chat;
    c.dm_scope = "fixture".into();
    c.me.id = "m".repeat(26);
    c.me.first_name = "Лев".into();
    c.users.insert(c.me.id.clone(), c.me.clone());
    c.team = "z".repeat(26);
    c.online = true;
    let uid = "v".repeat(26);
    c.users.insert(
        uid.clone(),
        User {
            id: uid.clone(),
            username: "demo".into(),
            first_name: "Вера".into(),
            ..Default::default()
        },
    );
    let now = jiff::Timestamp::now().as_millisecond();
    for (i, (title, preview)) in [
        ("Дизайн", "Начнём в одиннадцать"),
        ("Библиотека", "Спасибо за подборку!"),
        ("Тренировки", "Увидимся в парке"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = char::from(b'a' + i as u8).to_string().repeat(26);
        let at = now - i as i64 * 600000;
        c.channels.push(Channel {
            id: id.clone(),
            kind: "O".into(),
            team_id: c.team.clone(),
            name: format!("room{i}"),
            display_name: title.into(),
            last_post_at: at,
            last_root_post_at: at,
            ..Default::default()
        });
        c.members.insert(
            id.clone(),
            Membership {
                channel_id: id.clone(),
                ..Default::default()
            },
        );
        c.extra.snippets.insert(
            id.clone(),
            Post {
                id: format!("snippet{i}"),
                channel_id: id.clone(),
                user_id: uid.clone(),
                message: preview.into(),
                create_at: at,
                ..Default::default()
            },
        );
        if i == 0 {
            c.current = id;
        }
    }
    c.loading = true;
    c.just_opened = true;
    capture(&ctx, &dir, "loading22".into(), 940, false, |ctx| {
        let i = (ctx.input(|v| v.time) * 30.).round() as u32;
        ctx.style_mut(|s| s.animation_time = 0.125);
        let c = &mut a.state.chat;
        if i >= 49 && c.loading {
            c.loading = false;
            let messages = [
                "Доброе утро!",
                "Привет! Макеты готовы?",
                "Да, я выбрала обложку с морем.",
                "Отлично, покажем команде?",
                "Можно собраться завтра утром.",
                "Я свободен до двенадцати.",
                "Начнём в одиннадцать",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, text)| Post {
                id: format!("p{i}"),
                channel_id: c.current.clone(),
                user_id: if i % 2 == 0 {
                    uid.clone()
                } else {
                    c.me.id.clone()
                },
                message: text.into(),
                create_at: now - (6 - i as i64) * 60_000,
                ..Default::default()
            })
            .collect();
            c.feed.page(messages);
        }
        a.workspace(ctx);
    });
}
#[test]
#[ignore = "render synthetic formatting and selection frames"]
fn formatting22_preview() {
    let dir = std::env::var_os("MF_SHOT_DIR").unwrap();
    let ctx = Context::default();
    let mut a = App::new(&ctx, false);
    let c = &mut a.state.chat;
    c.dm_scope = "fixture".into();
    c.me.id = "m".repeat(26);
    c.me.first_name = "Лев".into();
    c.users.insert(c.me.id.clone(), c.me.clone());
    c.current = "a".repeat(26);
    c.online = true;
    c.channels.push(Channel {
        id: c.current.clone(),
        kind: "O".into(),
        display_name: "Дизайн".into(),
        ..Default::default()
    });
    let uid = "v".repeat(26);
    c.users.insert(
        uid.clone(),
        User {
            id: uid.clone(),
            username: "demo".into(),
            first_name: "Вера".into(),
            ..Default::default()
        },
    );
    let now = jiff::Timestamp::now().as_millisecond();
    let rows = [
        "Посмотрим макеты вместе?",
        "Конечно. Во сколько?",
        "В одиннадцать удобно?",
        "Да, пришлю повестку встречи.",
        "Здорово, спасибо!",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, text)| Post {
        id: format!("p{i}"),
        channel_id: c.current.clone(),
        user_id: if i % 2 == 0 {
            uid.clone()
        } else {
            c.me.id.clone()
        },
        message: text.into(),
        create_at: now - (5 - i as i64) * 60_000,
        ..Default::default()
    })
    .collect();
    c.feed.page(rows);
    let ch = c.current.clone();
    let id = Id::new(("compose", &c.dm_scope, &ch));
    *c.drafts.text(&ch) = "План встречи".into();
    capture(&ctx, &dir, "aa22".into(), 610, false, |ctx| {
        let i = (ctx.input(|v| v.time) * 30.).round() as u32;
        ctx.style_mut(|s| s.animation_time = 0.125);
        if matches!(i, 10 | 32 | 63) {
            ctx.data_mut(|d| d.insert_temp(id.with("format"), i != 32));
        }
        if i == 42 {
            *a.state.chat.drafts.text(&ch) =
                "План встречи\nОбсуждение макетов\nВопросы команды".into();
        }
        if i == 51 {
            let mut state = TextEdit::load_state(ctx, id).unwrap();
            let n = a.state.chat.drafts.get(&ch).chars().count();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(n),
                )));
            state.store(ctx, id);
            ctx.memory_mut(|m| m.request_focus(id));
        }
        a.composer(ctx);
        CentralPanel::default().show(ctx, |ui| a.feed(ui));
    });
}

#[test]
fn signals23_visual() {
 let Some(dir)=std::env::var_os("MF_SHOT_DIR")else{return};
 for (mode,width,light) in [(0,1090,false),(1,770,true),(2,1024,false),(3,560,true),(4,815,false),(5,540,false),(6,1090,false),(7,1090,false),(8,1090,false),(9,770,true),(10,1110,false),(11,430,true),(12,540,false),(13,650,true),(14,990,false),(15,695,false),(16,380,true),(17,570,false),(18,465,true),(19,540,true),(20,375,false),(21,940,false),(22,900,false),(23,800,true),(24,990,false),(25,990,false),(26,405,true),(27,375,false),(28,570,false),(29,370,true)] {
 let ctx=Context::default();
 let mut a=App::new(&ctx,false);
 let c=&mut a.state.chat;
 c.dm_scope="fixture".into();c.me.id="x".repeat(26);c.me.username="demo".into();c.online=true;c.team="z".repeat(26);
 c.extra.crt=true;
 let now=jiff::Timestamp::now().as_millisecond();
 for(i,(name,kind,n,tag))in [("Бухгалтерия","O",21,1),("Коллеги","G",50,0),("Мария","D",3,0),("Никита","D",2,1),("Дайджест","P",5,0)].into_iter().enumerate(){
 let id=char::from(b'a'+i as u8).to_string().repeat(26);let uid=char::from(b'k'+i as u8).to_string().repeat(26);
 let u=User{id:uid.clone(),username:format!("demo{i}"),first_name:if kind=="D"{name}else{"Алексей"}.into(),..Default::default()};
 c.users.insert(uid.clone(),u.clone());
 let at=now-i as i64*85000;
 c.channels.push(Channel{id:id.clone(),name:format!("{}__{}",c.me.id,uid),display_name:name.into(),kind:kind.into(),last_post_at:at,last_root_post_at:at,total_msg_count:n,total_msg_count_root:n,team_id:c.team.clone(),..Default::default()});
 c.members.insert(id.clone(),Membership{channel_id:id.clone(),mention_count:if kind=="D"{n}else{tag},notify_props:if i==4{serde_json::json!({"mark_unread":"mention"})}else{Default::default()},..Default::default()});
 let p=Post{id:char::from(b'p'+i as u8).to_string().repeat(26),channel_id:id.clone(),user_id:uid.clone(),message:["@demo Уточните дату встречи","Готовы к обсуждению","Доброе утро!","@demo Спасибо","Итоги недели"][i].into(),create_at:at,..Default::default()};
 c.track_signal(&p);c.extra.snippets.insert(id.clone(),p.clone());
 if i==0{c.current=id.clone();c.feed.page(vec![p.clone()]);}
 if matches!(mode,2|3|10|11|14|15|16){
 let last=Post{id:format!("reply{i}"),channel_id:id.clone(),root_id:p.id.clone(),user_id:uid,message:if tag>0{"@demo Посмотрите, пожалуйста"}else{"Обновил план на завтра"}.into(),create_at:at+10,..Default::default()};
 c.track_signal(&last);c.desk.previews.insert(p.id.clone(),Some(last));
 c.extra.tracked.push(matterflow::model::Thread{id:p.id.clone(),last_viewed_at:0,last_reply_at:at+10,participants:Some(vec![u]),unread_mentions:tag,unread_replies:n,reply_count:n+2,post:Some(p)});
 }
 }
 c.extra.categories.push(matterflow::model::Category{id:"work".into(),kind:"custom".into(),display_name:"Работа".into(),channel_ids:vec!["a".repeat(26),"b".repeat(26)],..Default::default()});
 if matches!(mode,2|3|10|11|14|15|16){c.desk.page=Shelf::Discussion;}
if matches!(mode,10|11|14|15|16) {
 let mut p=c.extra.tracked[0].post.clone().unwrap();
 p.message="Обновили макет главной страницы.\n\nПосмотрите, пожалуйста, как теперь выглядят карточки проектов на разных экранах. Все замечания можно оставить здесь.".into();
 if mode==15{p.message=p.message.repeat(7);}
 if mode==16{p.message.push_str("\nЕщё одна строка в конце.");}
 p.metadata=Some(Metadata{
 files:Some(vec![FileInfo{id:"f".repeat(26),name:"Макет страницы.pdf".into(),size:135000,..Default::default()}]),
 reactions:Some(["fire","heart","thumbsup","smile"].into_iter().map(|name|Reaction{user_id:p.user_id.clone(),post_id:p.id.clone(),emoji_name:name.into()}).collect()),
 ..Default::default()});
 c.extra.tracked[0].post=Some(p.clone());c.panel=Panel::Thread(p.id.clone());
 c.thread_ui.full_root=mode==14;
 c.results=vec![p.clone()];
 for i in 1..=4 {c.results.push(Post{id:format!("r{i}"),user_id:if i%2==0{c.me.id.clone()}else{"m".repeat(26)},root_id:p.id.clone(),channel_id:p.channel_id.clone(),message:["","Проверю на ноутбуке.","Спасибо!","Отступы выглядят хорошо.","Тогда оставляем этот вариант."][i].into(),create_at:now+60000*i as i64,..Default::default()});}
}
if mode==12 {a.dock.cfg.transliterate=true;a.state.chat.panel=Panel::Settings;a.settings_page=15;a.state.chat.extra.cfg=serde_json::json!({"ShowFullName":true});}
 if mode>=28 {a.qa_update_start(&ctx);}
if matches!(mode,17|18){
 a.dock.cfg.transliterate=true;
 a.state.chat.panel=Panel::Closed;
 a.qa_setup_start(&ctx);
}
let prefs=a.desktop.folders().entry(format!("{}-{}-{}",a.state.slot,a.state.chat.dm_scope,a.state.chat.team)).or_default();
 prefs.apply_flags([mode!=6,true,true,false,false]);
if mode==8 {prefs.show_folder("unread",false);}
if mode==9 {prefs.show_folder("unread",false);prefs.resolve_inbox(Some(false));}
if mode==6{prefs.skip_new.insert("b".repeat(26));}
if mode==21{
 prefs.qa_work();
 a.state.chat.extra.categories.push(matterflow::model::Category{id:"stars".into(),kind:"favorites".into(),..Default::default()});
}
if matches!(mode,22|23){
 a.dock.cfg.avatars=true;
 a.dock.cfg.compact_rows=mode==23;
 for (i,key) in ["m","n"].into_iter().enumerate(){a.state.chat.extra.presence.insert(key.repeat(26),if i==0{"online"}else{"away"}.into());}
}
if matches!(mode,7|21|24|25|26|27){a.state.isolated=true;ctx.data_mut(|d|d.insert_temp(Id::new("qa_name"),a.state.chat.channels[0].name.clone()));}
 capture(&ctx,&dir,format!("signals-{mode}.png"),width,light,|ctx|{
 if matches!(mode,24..=27) {
    if mode>=26 { a.state.chat.panel=Panel::Settings; a.settings_page=6; }
    else { a.workspace(ctx); }
    a.preferences(ctx);
}
else if mode==4{egui::CentralPanel::default().show(ctx,|ui|{
 ui.set_max_width(580.);
 a.desktop.alert_settings(ui,a.lang,&mut a.dock.cfg,&a.dock.webs,true,false);
    a.desktop.alert_reset(ui,a.lang,&mut a.dock.cfg);
});}
else if matches!(mode,5|19|20){
 let key=if mode==20{"e"}else{"a"}.repeat(26);
 super::super::choices::qa_alert_sheet(ctx,&a.state.chat,&key,mode==19);
 a.choice_sheet(ctx);
}
else if matches!(mode,2|3|10|11|14|15|16){a.discussions(ctx)}
else if mode==12{a.preferences(ctx)}
else if matches!(mode,17|18|28|29){a.first_chat(ctx)}
else if mode==13{egui::CentralPanel::default().show(ctx,|ui|{
 ui.set_width(520.);ui.heading("Панель задач и трей");
 super::super::notify::windows_badges(ui,a.lang,&mut a.dock.cfg.signals);
 });}
else{
    if mode==7 && ctx.cumulative_frame_nr()>=10 {
        let m=a.state.chat.members.get_mut(&"a".repeat(26)).unwrap();
        m.mention_count=0;m.msg_count=21;m.msg_count_root=21;
    }
    a.workspace(ctx)
}
});
if (25..=27).contains(&mode) { assert!(matches!(a.state.chat.panel,Panel::Settings));assert_eq!(a.settings_page,6); }
}
}

#[test]
fn hints24_corners() {
    for dpi in [1.,1.25,1.5,1.75,2.] {
        let ctx=Context::default();
        let _app=App::new(&ctx,false);
        let screen=Rect::from_min_size(Pos2::ZERO,vec2(590.,520.)/dpi);
        let mut time=0.;
        let text="Длинная подпись ".to_owned()+&"слово".repeat(18);
        let edge=screen.shrink(21.);
        for (index,point) in [edge.left_top(),edge.right_top(),edge.left_bottom(),edge.right_bottom()].into_iter().enumerate() {
            let id=ViewportId::from_hash_of(("test-child",index));
            let mut last=None;
            for step in 0..12 {
                time+=0.12;
                let mut raw=RawInput{viewport_id:id,screen_rect:Some(screen),time:Some(time),..Default::default()};
                raw.viewports.entry(id).or_default().native_pixels_per_point=Some(dpi);
                if step==1 {raw.events.push(Event::PointerMoved(point));}
                let out=ctx.run(raw,|ctx|{
                    palette(ctx,false);
                    CentralPanel::default().show(ctx, |ui| {
                        let rect=Rect::from_center_size(point,Vec2::splat(22.));
                        let b=ui.interact(rect,ui.id().with("corner"),Sense::click());
                        kit::detail_hint(&b,|ui|{ui.label(&text);});
                    });
                });
                if step>=9 {
                    let labels:Vec<_>=out.shapes.iter().filter_map(|s|match &s.shape {
                        Shape::Text(t) if t.galley.text()==text => Some(Rect::from_min_size(t.pos,t.galley.size())),
                        _=>None,
                    }).collect();
                    assert_eq!(labels.len(),1,"{dpi} {index}");
                    assert!(screen.expand(1.).contains_rect(labels[0]),"{dpi} {index} {labels:?}");
                    assert_eq!(*last.get_or_insert(labels[0]),labels[0]);
                }
            }
        }
    }
}

#[test]
fn hints24_profile() {
    for dpi in [1.,1.25,1.5,1.75,2.] {
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        let c=&mut a.state.chat;
        c.dm_scope="fixture".into();c.me.id="x".repeat(26);c.me.username="demo24".into();
        c.team="z".repeat(26);c.online=true;
        c.extra.cfg=serde_json::json!({"EnableCustomUserStatuses":true});
        c.extra.presence.insert(c.me.id.clone(),"online".into());
        let status="Перерыв ".to_owned()+&"длинноеслово".repeat(6);
        c.me.props=serde_json::json!({"customStatus":serde_json::json!({"text":status,"emoji":"coffee"}).to_string()});
        let screen=Rect::from_min_size(Pos2::ZERO,vec2(2300.,1080.)/dpi);
        let mut time=0.;
        let mut frame=|pos:Option<Pos2>| {
            time+=0.12;
            let mut raw=RawInput{screen_rect:Some(screen),time:Some(time),events:pos.map_or_else(Vec::new,|p|vec![Event::PointerMoved(p)]),..Default::default()};
            raw.viewports.get_mut(&ViewportId::ROOT).unwrap().native_pixels_per_point=Some(dpi);
            ctx.run(raw,|ctx| {palette(ctx,false);a.workspace(ctx);})
        };
        for _ in 0..6 { frame(None); }
        let r=ctx.data(|d| d.get_temp::<Rect>(Id::new("qa_me"))).unwrap();
        assert!(r.width()>=60.,"{r:?}");
        for (offset,expected) in [(vec2(20.,0.),"demo24"),(vec2(30.8,10.8),"В сети"),(vec2(50.,0.),status.as_str()),(vec2(19.,0.),"demo24"),(vec2(120.,0.),"")] {
            frame(Some(r.left_center()+offset));
            for _ in 0..6{frame(None);}
            let mut found=Vec::new();
            for s in frame(None).shapes {
                if let Shape::Text(t)=s.shape {
                    let text=t.galley.text();
                    if ["demo24","В сети",&status].contains(&text) {
                        let rect=Rect::from_min_size(t.pos,t.galley.size());
                        assert!(screen.expand(1.).contains_rect(rect),"{dpi} {rect:?}");
                        found.push(text.to_string());
                    }
                }
            }
            assert_eq!(found.join("|"),expected,"{dpi} {r:?}");
        }
    }
}

#[test]
fn hints24_screens() {
    let Some(dir)=std::env::var_os("MF_SHOT_DIR")else{return};
    for mode in ["status","presence","avatar"] {
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        let c=&mut a.state.chat;
        c.dm_scope="fixture".into();c.me.id="x".repeat(26);c.me.username="demo24".into();
        c.team="z".repeat(26);c.online=true;
        c.extra.cfg=serde_json::json!({"EnableCustomUserStatuses":true});
        c.extra.presence.insert(c.me.id.clone(),"online".into());
        c.me.props=serde_json::json!({"customStatus":serde_json::json!({"text":"На перерыве до 15 часов. После перерыва отвечу на сообщения.","emoji":"coffee"}).to_string()});
        capture(&ctx,&dir,format!("profile-{mode}.png"),1024,false,|ctx|a.workspace(ctx));
    }
}

#[test]
fn guide24_screens() {
    let Some(dir)=std::env::var_os("MF_SHOT_DIR") else {return};
    for (light,en) in [(false,false),(true,true)] {
        for (i,page) in [0,1,4,2].into_iter().enumerate() {
            let ctx=Context::default();
            let mut a=App::new(&ctx,false);
            a.state.chat.dm_scope="fixture".into();
            a.state.chat.team="team".into();
            a.lang=Lang(en);a.light=light;
            a.qa_update_start(&ctx);
            a.qa_guide_page(page);
            let mode=if en{"en"}else{"ru"};
            capture(&ctx,&dir,format!("guide-{mode}-{}.png",i+1),640,light,|ctx|{
                CentralPanel::default().show(ctx,|_|{});
                a.first_chat(ctx);
            });
        }
    }
}

fn capture(
    ctx: &Context,
    folder: &std::ffi::OsStr,
    filename: String,
    width: u32,
    light: bool,
    mut draw: impl FnMut(&Context),
) {
    use eframe::egui::{ImageData, epaint::Primitive};
    let mut tex = std::collections::HashMap::<TextureId, ColorImage>::new();
    let mut repeat = std::collections::HashSet::new();
    let menu = filename.starts_with("update-");
    let scroll=filename=="scroll22";
    let loading=filename=="loading22";
    let aa=filename=="aa22";
    let motion=filename=="motion22" || scroll || loading || aa;
    let retained=filename=="signals-7.png";
let pins=filename=="signals-21.png";
    let alerts=match filename.as_str() {"signals-24.png"=>1,"signals-25.png"=>2,"signals-26.png"=>3,"signals-27.png"=>4,_=>0};
let frames = if matches!(filename.as_str(),"ktalk-start.png"|"ktalk-call.png"){16}else if alerts==1{10}else if alerts>1{21}else if pins{12}else if retained{26}else if aa{91}else if loading{78}else if scroll{246}else if matches!(filename.as_str(),"cover22.png"|"media-video.png"){54}else if motion {98} else if menu { 8 } else { 5 };
    for i in 0..frames {
        let profile=filename.starts_with("profile-");
        let hover = filename.starts_with("ticks-") || profile;
        let at = ctx.data(|d| d.get_temp::<Rect>(Id::new(if profile{"qa_me"}else{"qa_read_mark"})));
        let out = ctx.run(
            RawInput {
                time: if filename.starts_with("open26-") {Some(i as f64 * 0.16)} else {(hover || menu || motion || alerts>0).then_some(i as f64 * if motion {1./30.} else if menu || alerts>0 {0.05} else {1.0})},
                events: if alerts>0{
    let intent = if alerts>=3 {
        Some((4, Id::new(("qa_notification",if alerts==3{"folders"}else{"events"})),PointerButton::Primary))
    }else if i<9 {
        Some((4, Id::new("qa_unread"),PointerButton::Secondary))
    }else if alerts==2 { Some((10, Id::new("qa_folder_alerts"),PointerButton::Primary)) }else{None};
    if let Some((n,id,button))=intent && (i==n || i==n+1){
        let pos=ctx.data(|d| d.get_temp::<Rect>(id)).expect("Missing settings shortcut").center();
        vec![Event::PointerMoved(pos),Event::PointerButton{pos,button,pressed:i==n,modifiers:Default::default()}]
    }else{vec![Event::PointerGone]}
}else if pins && matches!(i,4|5){
                let pos=ctx.data(|d|d.get_temp::<Rect>(Id::new("qa_channel"))).unwrap().center();
                vec![Event::PointerMoved(pos),Event::PointerButton{pos,button:PointerButton::Secondary,pressed:i==4,modifiers:Default::default()}]
            }else if retained {
[(3,"qa_unread"),(7,"qa_channel")].into_iter().find(|(n,_)|i==*n||i==n+1).map(|(n,key)|{
let pos=ctx.data(|d|d.get_temp::<Rect>(Id::new(key))).expect(key).center();
vec![Event::PointerMoved(pos),Event::PointerButton{pos,button:PointerButton::Primary,pressed:i==n,modifiers:Default::default()}]
}).unwrap_or_else(||vec![Event::PointerGone])
} else if scroll {
                [(12,"qa_missed"),(40,"qa_latest"),(68,"qa_mention"),(125,"qa_unread"),(148,"qa_all"),(171,"qa_channel"),(196,"qa_channel"),(221,"qa_channel")].into_iter().find(|(n,_)|i==*n||i==n+1).map(|(n,key)|{
                    let pos=ctx.data(|d|d.get_temp::<Rect>(Id::new(key))).expect(key).center();
                    vec![Event::PointerMoved(pos),Event::PointerButton{pos,button:PointerButton::Primary,pressed:i==n,modifiers:Default::default()}]
                }).unwrap_or_else(||vec![Event::PointerGone])
            } else if menu && (i == 2 || i == 3) {
                    let pos = ctx
                        .data(|d| d.get_temp::<Rect>(Id::new("qa_upgrade")))
                        .unwrap()
                        .center();
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: i == 2,
                            modifiers: Default::default(),
                        },
                    ]
                } else {
                    at.filter(|_| hover && i == 1)
                        .map_or_else(Vec::new, |r| vec![Event::PointerMoved(if profile { r.left_center()+match filename.as_str(){"profile-status.png"=>vec2(50.,0.),"profile-presence.png"=>vec2(30.8,10.8),_=>vec2(20.,0.)} } else {r.center()})])
                },
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width as f32, 715.))),
                ..Default::default()
            },
            |ctx| {
                IS_LIGHT.set(light);
                palette(ctx, light);
                draw(ctx)
            },
        );
        for (id, delta) in out.textures_delta.set {
            if delta.options.wrap_mode == TextureWrapMode::Repeat {
                repeat.insert(id);
            }
            let ImageData::Color(im) = delta.image;
            if let Some([x, y]) = delta.pos {
                let d = tex.get_mut(&id).unwrap();
                for j in 0..im.size[1] {
                    for k in 0..im.size[0] {
                        d[(x + k, y + j)] = im[(k, j)]
                    }
                }
            } else {
                tex.insert(id, (*im).clone());
            }
        }
        if aa && matches!(i,2..=9|18..=31|39..=41|49..=50|53..=62|71..=90) || loading && matches!(i,2..=4|58..=77) || scroll && matches!(i,2..=11|25..=39|53..=67|81..=84|87..=97|111..=124|134..=147|157..=170|180..=195|205..=220|230..=245) || !aa && !loading && !scroll && motion && matches!(i,1..=2|4..=15|22..=28|35..=42|51..=58|60..=77|86..=97){
            std::fs::copy(std::path::Path::new(folder).join(format!("frame-{:03}.png",i-1)),std::path::Path::new(folder).join(format!("frame-{i:03}.png"))).unwrap();
            continue;
        }
        if !motion && i != frames - 1 {
            continue;
        }
        let mut img = image::RgbImage::new(width, 715);
        for p in ctx.tessellate(out.shapes, 1.) {
            let Primitive::Mesh(m) = p.primitive else {
                continue;
            };
            let Some(t) = tex.get(&m.texture_id) else {
                continue;
            };
            for vs in m.indices.chunks_exact(3) {
                let [a, b, c] = [vs[0], vs[1], vs[2]].map(|x| m.vertices[x as usize]);
                let u = b.pos - a.pos;
                let v = c.pos - a.pos;
                let det = u.x * v.y - u.y * v.x;
                if det.abs() < 0.00001 {
                    continue;
                }
                let r = Rect::from_two_pos(a.pos, b.pos)
                    .union(Rect::from_min_max(c.pos, c.pos))
                    .intersect(p.clip_rect)
                    .intersect(Rect::from_min_size(Pos2::ZERO, vec2(width as f32, 715.)));
                for y in r.min.y as u32..r.max.y.ceil() as u32 {
                    for x in r.min.x as u32..r.max.x.ceil() as u32 {
                        let z = pos2(x as f32 + 0.5, y as f32 + 0.5) - a.pos;
                        let f = (z.x * v.y - z.y * v.x) / det;
                        let g = (u.x * z.y - u.y * z.x) / det;
                        let h = 1. - f - g;
                        if f < 0. || g < 0. || h < 0. {
                            continue;
                        }
                        let uv = a.uv.to_vec2() * h + b.uv.to_vec2() * f + c.uv.to_vec2() * g;
                        let uv = if repeat.contains(&m.texture_id) {
                            vec2(uv.x.rem_euclid(1.), uv.y.rem_euclid(1.))
                        } else {
                            uv
                        };
                        let tx = t.pixels[((uv.x * t.size[0] as f32) as usize).min(t.size[0] - 1)
                            + ((uv.y * t.size[1] as f32) as usize).min(t.size[1] - 1) * t.size[0]]
                            .to_array();
                        let color = |k: usize| {
                            (a.color.to_array()[k] as f32 * h
                                + b.color.to_array()[k] as f32 * f
                                + c.color.to_array()[k] as f32 * g)
                                * tx[k] as f32
                                / 255.
                        };
                        let px = img.get_pixel_mut(x, y);
                        for k in 0..3 {
                            px[k] = (color(k) + px[k] as f32 * (1. - color(3) / 255.)) as u8
                        }
                    }
                }
            }
        }
        let name=if motion{format!("frame-{i:03}.png")}else{filename.clone()};
        img.save(std::path::Path::new(folder).join(name))
            .unwrap();
    }
}

#[test]
#[ignore = "Local TLS server with a deliberately untrusted certificate"]
fn offline_webview25_certificate() {
    use crate::ui::express::{AccessProblem, Express, Phase};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let port = std::env::var("MF_TLS_TEST_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let ctx = Context::default();
    let class: Vec<_> = "STATIC\0".encode_utf16().collect();
    let parent = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            740,
            520,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!parent.is_null());
    let mut web = Express::new(false);
    web.root = std::env::temp_dir().join(format!("mf-web25-{}", std::process::id()));
    std::fs::create_dir(&web.root).unwrap();
    for _ in 0..2 {
        web.start(
            &ctx,
            &format!("https://127.0.0.1:{port}/"),
            "",
            false,
            false,
        );
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(22) {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            web.pump(&ctx, parent, 0);
            if !web.active() {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        println!("TLS webview {:?} warning {:?}", web.phase, web.warning);
        assert_eq!(web.phase, Phase::Access(AccessProblem::Chain));
        assert!(!web.active() && !web.signed);
    }
    unsafe {
        DestroyWindow(parent);
    }
}

#[test]
#[ignore = "isolated WebView2 profiles on loopback"]
fn offline_webview25_profiles() {
    use crate::ui::express::{LAB, Phase};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let listener = TcpListener::bind("127.0.0.1:18073").unwrap();
    listener.set_nonblocking(true).unwrap();
    let ctx = Context::default();
    let mut a = App::new(&ctx, false);
    let class: Vec<_> = "STATIC\0".encode_utf16().collect();
    let parent = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            740,
            520,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!parent.is_null());
    a.desktop.hwnd = parent;
    let first = Page::Express;
    let dir = std::env::temp_dir().join(format!("mf25-{:016x}", rand::random::<u64>()));
    std::fs::create_dir(&dir).unwrap();
    let d = &mut a.dock;
    d.webs.get_mut(&first).unwrap().root = dir.clone();
    let second = d.add(Account::fresh(true)).unwrap();
    assert_eq!(d.webs[&second].root, dir);
    assert_eq!(d.cfg.accounts[1].url, LAB);
    d.initialized = true;

    let mut visits = [0; 3];
    let mut child_seen = false;
    for (stage, p) in [first, second, first, second, first, second]
        .into_iter()
        .enumerate()
    {
        let expected = if p == first { 1 } else { 2 };
        if stage == 2 || stage == 3 {
            d.webs.get_mut(&p).unwrap().stop(Phase::Off);
        }
        d.select(&ctx, &mut a.state, p);
        let began = Instant::now();
        let mut frames = 0;
        while began.elapsed() < Duration::from_secs(18) {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if let Ok((mut stream, _)) = listener.accept() {
                stream
                    .set_read_timeout(Some(Duration::from_millis(100)))
                    .unwrap();
                let mut buf = [0; 4096];
                if let Ok(n) = stream.read(&mut buf) {
                    let text = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                    let mut headers = String::new();
                    let page = if text.starts_with("get / ") {
                        if visits[expected] == 0 {
                            assert!(!text.contains("cookie: fixture="), "cross-profile cookie");
                        } else {
                            assert!(
                                text.contains(&format!("cookie: fixture={expected}")),
                                "lost profile cookie"
                            );
                        }
                        visits[expected] += 1;
                        headers = format!(
                            "Set-Cookie: fixture={expected}; Path=/; Max-Age=3600; HttpOnly\r\n"
                        );
                        if stage == 1 {
                            "<script>window.postMessage({type:'appLoaded',payload:false},location.origin);window.open('/popup','signin');</script>"
                        } else {
                            "<script>window.postMessage({type:'login'},location.origin)</script>"
                        }
                    } else if text.starts_with("get /popup ") {
                        assert!(text.contains("cookie: fixture=2"));
                        child_seen = true;
                        "<title>Local sign in</title>"
                    } else {
                        "ok"
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\n{headers}Cache-Control: no-store\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n{page}"
                    );
                }
            }
            d.update(&ctx, &mut a.state, &mut a.desktop);
            let _ = ctx.run(Default::default(), |ctx| {
                d.apply_visibility(ctx, &mut a.state, &mut a.desktop)
            });
            let w = &d.webs[&p];
            if w.loaded
                && w.shown
                && (if stage == 1 {
                    child_seen && w.windows() == 2 && w.phase == Phase::Login
                } else {
                    w.signed
                })
            {
                frames += 1;
                if frames > 5 {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(18));
        }
        let w = &d.webs[&p];
        println!(
            "stage={stage} visits={visits:?} active={} shown={} phase={:?} child={child_seen} windows={}",
            w.active(),
            w.shown,
            w.phase,
            w.windows()
        );
        assert!(frames > 5);
        if stage == 1 {
            a.desktop.hidden = true;
            let _ = ctx.run(Default::default(), |ctx| {
                d.apply_visibility(ctx, &mut a.state, &mut a.desktop)
            });
            a.desktop.hidden = false;
            assert!(d.webs[&second].active(), "minimize lost login");
            assert_eq!(d.webs[&second].windows(), 2);
        }
        if stage == 2 {
            assert_eq!(d.webs[&second].windows(), 2, "switch lost popup");
        }
    }
    assert_eq!(visits, [0, 2, 2]);
    // The test never calls the shell balloon path or a real service.
    d.page = Page::Mattermost;
    for p in [first, second] {
        let w = d.webs.get_mut(&p).unwrap();
        assert!(w.hosted_notifications);
        w.change_permission(0, Some(true));
    }
    let start = Instant::now();
    let mut fired = false;
    while start.elapsed() < Duration::from_secs(8) {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        d.update(&ctx, &mut a.state, &mut a.desktop);
        let _ = ctx.run(Default::default(), |ctx| {
            d.apply_visibility(ctx, &mut a.state, &mut a.desktop)
        });
        if !fired && [first, second].iter().all(|p| d.webs[p].decisions[0]==Some(true)) {
            use webview2_com::ExecuteScriptCompletedHandler;
            let script:Vec<u16> = "if (document.hidden) window.qa = new Notification('Local QA',{tag:'shared',silent:true})\0".encode_utf16().collect();
            for p in [first,second] {
                assert!(!d.webs[&p].shown);
                let view=d.webs[&p].lab_view().unwrap();
                unsafe {
                    view.ExecuteScript(windows::core::PCWSTR(script.as_ptr()),
                        &ExecuteScriptCompletedHandler::create(Box::new(|_,_|Ok(())))).unwrap();
                }
            }
            fired=true;
        }
        a.desktop.enqueue_web(d,false);
        if [first,second].iter().all(|&p|a.desktop.web_pending(p)==1){break}
        std::thread::sleep(Duration::from_millis(15));
    }
    for p in [first,second] {
        assert_eq!(a.desktop.web_pending(p),1,"hidden profile {p:?}, fired={fired}, stats={}",d.webs[&p].stats());
    }
    println!("Two hidden profiles, same tag, separate delivery queues OK");
    d.page = second;
    d.cfg.accounts[1].background = false;
    d.cfg.accounts[1].consent = false;
    a.desktop.hidden = true;
    let _ = ctx.run(Default::default(), |ctx| {
        d.apply_visibility(ctx, &mut a.state, &mut a.desktop)
    });
    assert!(!d.webs[&second].active() && d.webs[&second].resume_visible);
    a.desktop.hidden = false;
    let _ = ctx.run(Default::default(), |ctx| {
        d.apply_visibility(ctx, &mut a.state, &mut a.desktop)
    });
    assert!(d.webs[&second].active() && !d.webs[&second].resume_visible);
    d.page = Page::Settings;
    d.webs.get_mut(&second).unwrap().stop(Phase::Off);
    d.resume_background(&ctx,second);
    assert!(!d.webs[&second].active(), "background disabled");
    d.cfg.accounts[1].background = true;
    d.cfg.accounts[1].consent = true;
    d.resume_background(&ctx,second);
    assert!(d.webs[&second].active(), "explicit opt-in must restart a parked profile");
    assert_eq!(d.page, Page::Settings);
    d.detached.insert(second);
    let w = d.webs.get_mut(&second).unwrap();
    let failure = Phase::Access(express::AccessProblem::Chain);
    w.stop(failure);
    w.detach_closed = true;
    d.page = first;
    d.update(&ctx, &mut a.state, &mut a.desktop);
    assert_eq!(d.page, second);
    assert!(!d.detached.contains(&second));
    assert_eq!(d.webs[&second].phase, failure);
    assert!(!d.webs[&second].active());
    for w in d.webs.values_mut() {
        w.stop(Phase::Off);
    }
    a.desktop.hwnd = std::ptr::null_mut();
    unsafe {
        DestroyWindow(parent);
    }
}

#[test]
fn web26_background_choice_survives_settings_detour() {
    let ctx=Context::default();
    let mut a=App::new(&ctx,false);
    let d=&mut a.dock;
    d.page=Page::Express;
    d.webs.get_mut(&Page::Express).unwrap().phase=Phase::Unknown;
    d.cfg.accounts[0].background=true;
    d.cfg.accounts[0].consent=false;
    d.select(&ctx,&mut a.state,Page::Settings);
    assert_eq!(d.ask_background,None);
    d.select(&ctx,&mut a.state,Page::Mattermost);
    assert_eq!(d.ask_background,Some(Page::Express));
    assert!(!d.cfg.accounts[0].consent);
    assert_eq!(Account::fresh(false).url,express::HOME);
}

#[test]
fn welcome_does_not_retarget_saved_account() {
    let mut d = Services::new(Prefs::default(), false);
    d.cfg.accounts[0].url = "https://first.example.invalid/".into();
    d.cfg.accounts[0].trusted = "https://login.example.invalid".into();
    let url = "https://second.example.invalid/";
    let second = d.welcome_web(url.into()).unwrap();
    assert_ne!(second, Page::Express);
    assert_eq!(d.cfg.accounts[0].url, "https://first.example.invalid/");
    assert_eq!(d.cfg.accounts[0].trusted, "https://login.example.invalid");
    assert!(d.cfg.accounts[1].trusted.is_empty());
    assert!(!d.cfg.accounts[1].consent);
    assert_eq!(d.welcome_web(url.into()), Some(second));
    assert_eq!(d.cfg.accounts.len(), 2);
}

#[test]
fn profiles25_independent_signin_forms() {
    let ctx = Context::default();
    let mut app = App::new(&ctx, false);
    app.state.isolated = true;
    app.state.slot = 0;
    let host = "https://same.example.invalid";
    app.state.form.address = host.into();
    app.state.form.system_only_for = Some(host.into());
    app.state.form.password.push_str("fixture");
    let other = app.dock.add_native(&ctx, &app.state, 1).unwrap();
    let state = app.dock.controller_mut(&mut app.state, other).unwrap();
    assert_eq!(state.slot, 1);
    state.form.address = host.into();
    assert!(state.form.system_only_for.is_none());
    assert!(state.form.password.is_empty());
    state.form.code.push_str("123456");
    assert!(app.state.form.code.is_empty());
    assert_eq!(app.state.form.system_only_for.as_deref(), Some(host));
    assert_eq!(app.state.form.password.as_str(), "fixture");
}

#[path = "ktalk_qa.rs"] mod ktalk_tests;
#[path = "split_qa.rs"] mod split_tests;
