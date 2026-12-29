//! Explicit loopback UI run. Never reads the normal credential entry.
#[path = "../src/controller.rs"]
mod controller;
#[path = "../assets/mark.rs"]
mod mark;
#[path = "../src/ui/mod.rs"]
mod ui;
use eframe::egui::*;
use std::time::{Duration, Instant};
struct Check {
    app: ui::App,
    phase: u8,
    start: Instant,
    at: Instant,
    waiting: bool,
    typed: bool,
    events: std::collections::VecDeque<Vec<Event>>,
}
impl eframe::App for Check {
    fn raw_input_hook(&mut self, _: &Context, input: &mut RawInput) {
        if let Some(mut events) = self.events.pop_front() {
            input.events.append(&mut events)
        }
    }
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        ctx.data_mut(|d| {
            d.insert_temp(Id::new("qa"), true);
            d.insert_temp(Id::new("qa_name"), "design".to_string())
        });
        self.app.render_native(ctx, frame);
        if self.start.elapsed().as_secs() > 295 {
            panic!("UI timeout at phase {}", self.phase)
        }
        ctx.request_repaint_after(Duration::from_millis(70));
        let s = &mut self.app.state;
        if self.phase == 26 && !self.typed && !s.chat.drafts.get(&s.chat.current).is_empty() {
            self.typed = true;
            println!(
                "Text in detached editor after {} us",
                self.at.elapsed().as_micros()
            );
        }
        if self.phase >= 2 && self.phase < 14 && self.at.elapsed() > Duration::from_secs(18) {
            panic!("stalled at {}", self.phase)
        }
        if let Some(e) = s.error {
            panic!("phase {}: {:?}", self.phase, e)
        }
        if self.waiting {
            if let Some(img) = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            }) {
                let dir = std::env::var("FLOW_QA_OUT").unwrap();
                let file = std::fs::File::create(format!("{dir}/view-{}.png", self.phase)).unwrap();
                let mut enc = png::Encoder::new(file, img.width() as u32, img.height() as u32);
                enc.set_compression(png::Compression::Fast);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header()
                    .unwrap()
                    .write_image_data(
                        &img.pixels
                            .iter()
                            .flat_map(|p| p.to_array())
                            .collect::<Vec<_>>(),
                    )
                    .unwrap();
                self.waiting = false;
                match self.phase {
                    0 => {
                        s.form.address = "http://127.0.0.1:18065".into();
                        s.probe()
                    }
                    1 => {
                        s.form.name = "flowanna".into();
                        s.form.password = std::env::var("FLOW_TEST_PASSWORD").unwrap().into();
                        assert_eq!(self.app.dock.cfg.names, 1);
                        s.form.remember = false;
                        s.login()
                    }
                    phase => {
                        let click = |events: &mut std::collections::VecDeque<Vec<Event>>,
                                     key: &str| {
                            let r = ctx
                                .data(|d| d.get_temp::<Rect>(Id::new(key)))
                                .unwrap_or_else(|| panic!("missing {key}"));
                            let pos = r.center();
                            println!("click {key} at {pos:?}");
                            for pressed in [true, false] {
                                events.push_back(vec![
                                    Event::PointerMoved(pos),
                                    Event::PointerButton {
                                        pos,
                                        button: PointerButton::Primary,
                                        pressed,
                                        modifiers: Modifiers::NONE,
                                    },
                                ]);
                            }
                            events.push_back(vec![Event::PointerGone]);
                        };
                        let key = |key, modifiers| {
                            vec![
                                Event::Key {
                                    key,
                                    modifiers,
                                    physical_key: None,
                                    pressed: true,
                                    repeat: false,
                                },
                                Event::Key {
                                    key,
                                    modifiers,
                                    physical_key: None,
                                    pressed: false,
                                    repeat: false,
                                },
                            ]
                        };
                        let esc = || key(Key::Escape, Modifiers::NONE);
                        match phase {
                            2 => click(&mut self.events, "qa_dm"),
                            3 => {
                                assert_eq!(s.chat.active().unwrap().kind, "D");
                                click(&mut self.events, "qa_channel")
                            }
                            4 => {
                                assert_eq!(s.chat.active().unwrap().name, "design");
                                click(&mut self.events, "qa_author")
                            }
                            5 => {
                                assert!(matches!(s.chat.panel, controller::Panel::Profile(_)));
                                self.events.push_back(esc());
                                self.events.push_back(vec![]);
                            }
                            6 => click(&mut self.events, "qa_thread"),
                            7 => {
                                assert!(matches!(s.chat.panel, controller::Panel::Thread(_)));
                                assert!(s.chat.results.len() >= 3);
                                self.events.push_back(key(Key::K, Modifiers::CTRL));
                                self.phase = 99;
                            }
                            100 => {
                                assert!(
                                    s.chat.lookup.active
                                        && matches!(s.chat.panel, controller::Panel::Thread(_))
                                );
                                self.events.push_back(esc());
                            }
                            101 => {
                                assert!(
                                    !s.chat.lookup.active
                                        && matches!(s.chat.panel, controller::Panel::Thread(_))
                                );
                                let r = ctx
                                    .data(|d| d.get_temp::<Rect>(Id::new("qa_side")))
                                    .unwrap();
                                let pos = r.left_center() + vec2(3., 0.);
                                let dst = pos - vec2(65., 0.);
                                ctx.data_mut(|d| d.insert_temp(Id::new("old_width"), r.width()));
                                let pointer = |pos, pressed| Event::PointerButton {
                                    pos,
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Modifiers::NONE,
                                };
                                self.events
                                    .push_back(vec![Event::PointerMoved(pos), pointer(pos, true)]);
                                self.events.push_back(vec![Event::PointerMoved(dst)]);
                                self.events.push_back(vec![Event::PointerMoved(dst)]);
                                self.events.push_back(vec![pointer(dst, false)]);
                                self.events.push_back(vec![Event::PointerGone]);
                            }
                            102 => {
                                let old = ctx
                                    .data(|d| d.get_temp::<f32>(Id::new("old_width")))
                                    .unwrap();
                                println!(
                                    "Thread resize {old} -> {}",
                                    self.app.dock.cfg.thread_width
                                );
                                assert!(self.app.dock.cfg.thread_width > old + 25.);
                                self.events.push_back(esc());
                                self.phase = 7;
                            }
                            8 => click(&mut self.events, "qa_emoji"),
                            9 => {
                                assert!(s.chat.extra.picker.is_some());
                                self.events.push_back(esc());
                            }
                            10 => click(&mut self.events, "qa_image"),
                            11 => {
                                assert!(s.chat.extra.viewer.is_some());
                                self.events.push_back(vec![Event::MouseWheel {
                                    delta: vec2(0., 120.),
                                    unit: MouseWheelUnit::Point,
                                    modifiers: Modifiers::CTRL,
                                }]);
                                self.phase = 129;
                            }
                            130 => self.events.push_back(key(Key::Num0, Modifiers::CTRL)),
                            131 => self.events.push_back(key(Key::ArrowLeft, Modifiers::NONE)),
                            132 => self.events.push_back(key(Key::ArrowRight, Modifiers::NONE)),
                            133 => self.events.push_back(esc()),
                            134 => {
                                assert!(s.chat.extra.viewer.is_none());
                                self.phase = 139;
                            }
                            n @ 140..=159 => {
                                let proc = std::process::id();
                                println!("viewer cycle {n} pid={proc}");
                                if n % 2 == 0 {
                                    assert!(s.chat.extra.viewer.is_none());
                                    click(&mut self.events, "qa_image")
                                } else {
                                    assert!(s.chat.extra.viewer.is_some());
                                    self.events.push_back(esc())
                                }
                            }
                            160 => {
                                assert!(s.chat.extra.viewer.is_none());
                                self.phase = 11;
                                self.events.push_back(key(Key::F, Modifiers::CTRL))
                            }
                            12 => {
                                assert_eq!(s.chat.lookup.scope.as_ref(), Some(&s.chat.current));
                                s.chat.filter = "палитру".into();
                                s.lookup(0)
                            }
                            13 => {
                                assert!(!s.chat.lookup.posts.is_empty());
                                s.close_lookup();
                                click(&mut self.events, "qa_settings")
                            }
                            14 => {
                                assert!(matches!(s.chat.panel, controller::Panel::Settings));
                                click(&mut self.events, "qa_appearance");
                                self.phase = 79;
                            }
                            80 => {
                                click(&mut self.events, "qa_light");
                                self.phase = 14;
                                self.events.push_back(esc());
                                self.events.push_back(esc());
                                ctx.set_zoom_factor(0.8);
                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(780., 570.)));
                            }
                            15 => {
                                click(&mut self.events, "qa_custom");
                            }
                            16 => {
                                assert!(s.chat.feed.posts.iter().any(|p| {
                                    p.reactions().iter().any(|v| {
                                        v.user_id == s.chat.me.id && v.emoji_name == "flowcircle"
                                    })
                                }));
                                click(&mut self.events, "qa_custom");
                                let recipient = s.chat.me.id.clone();
                                s.rt.spawn(async move {
                                    let (b, u) =
                                        matterflow::api::Api::new("http://127.0.0.1:18065")
                                            .unwrap()
                                            .login(
                                                "flowivan",
                                                &std::env::var("FLOW_TEST_PASSWORD").unwrap(),
                                                "",
                                            )
                                            .await
                                            .unwrap();
                                    let channel = b.direct(&u.id, &recipient).await.unwrap().id;
                                    b.send(
                                        &channel,
                                        "Вижу оба варианта, спасибо!",
                                        &format!("{}:{}", u.id, rand::random::<u64>()),
                                        "",
                                    )
                                    .await
                                    .unwrap();
                                    b.logout().await.unwrap();
                                });
                            }
                            17 => {
                                assert!(!s.chat.feed.posts.iter().any(|p| {
                                    p.reactions().iter().any(|v| {
                                        v.user_id == s.chat.me.id && v.emoji_name == "flowcircle"
                                    })
                                }));
                                let ids: Vec<_> =
                                    s.chat.channels.iter().map(|c| c.id.clone()).collect();
                                let now = Instant::now();
                                for id in ids.iter().cycle().take(100) {
                                    s.open(id.clone());
                                }
                                let id = s
                                    .chat
                                    .channels
                                    .iter()
                                    .find(|ch| ch.name == "design")
                                    .unwrap()
                                    .id
                                    .clone();
                                s.open(id);
                                println!(
                                    "100 rapid switches queued in {} ms",
                                    now.elapsed().as_millis()
                                );
                            }
                            18 => {
                                assert_eq!(s.chat.active().unwrap().name, "design");
                                assert!(
                                    s.chat
                                        .feed
                                        .posts
                                        .iter()
                                        .all(|p| p.channel_id == s.chat.current)
                                );
                                if s.chat.extra.crt {
                                    click(&mut self.events, "qa_manage");
                                    self.phase = 89;
                                } else {
                                    println!("CRT disabled")
                                };
                            }
                            90 => click(&mut self.events, "qa_recommend"),
                            91 => click(&mut self.events, "qa_recommend_thread"),
                            92 => self.events.push_back(esc()),
                            93 => {
                                click(&mut self.events, "qa_discussions");
                                self.phase = 18;
                            }
                            19 => {
                                if s.chat.extra.crt {
                                    assert!(matches!(
                                        s.chat.desk.page,
                                        controller::planner::Shelf::Discussion
                                    ));
                                }
                                click(&mut self.events, "qa_drafts")
                            }
                            20 => {
                                assert!(matches!(
                                    s.chat.desk.page,
                                    controller::planner::Shelf::Drafts
                                ));
                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                                    1220., 780.,
                                )));
                                ctx.set_zoom_factor(1.2)
                            }
                            21 => ctx.set_zoom_factor(1.6),
                            22 => click(&mut self.events, "services_tab"),
                            23 => {
                                ctx.set_zoom_factor(1.0);
                                s.chat.desk.page = controller::planner::Shelf::Chat;
                                self.app.dock.select(ctx, s, ui::services::Page::Mattermost);
                            }
                            24 => {
                                self.app.dock.detach(ctx, s, ui::services::Page::Mattermost);
                            }
                            25 => {
                                assert_eq!(
                                    self.app.dock.detached.iter().copied().next(),
                                    Some(ui::services::Page::Mattermost)
                                );
                                #[cfg(feature = "lab")]
                                unsafe {
                                    use windows_sys::Win32::UI::WindowsAndMessaging::*;
                                    let h = ui::express::test_mm().unwrap();
                                    PostMessageW(h, WM_KEYDOWN, 65, 0x001e0001);
                                    PostMessageW(h, WM_CHAR, 'Ж' as usize, 0x001e0001);
                                    PostMessageW(h, WM_KEYUP, 65, 0xc01e0001);
                                }
                            }
                            26 => {
                                println!(
                                    "Window text changed {}",
                                    !s.chat.drafts.get(&s.chat.current).is_empty()
                                );
                                self.app.dock.detach(ctx, s, ui::services::Page::Mattermost);
                            }
                            27 => {
                                #[cfg(feature = "lab")]
                                {
                                    assert!(self.typed);
                                    assert!(!s.chat.drafts.get(&s.chat.current).is_empty());
                                }
                                assert!(self.app.dock.detached.iter().copied().next().is_none());
                                ctx.set_zoom_factor(0.8);
                            }
                            28 => {
                                ctx.set_zoom_factor(1.0);
                                self.app.dock.cfg.classic = true;
                            }
                            29 => {
                                self.app.dock.cfg.classic = false;
                                self.app.dock.cfg.text_size = 19;
                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(780., 596.)));
                            }
                            30 => {
                                ctx.set_zoom_factor(1.2);
                            }
                            31 => {
                                ctx.set_zoom_factor(1.6);
                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                                    1030., 632.,
                                )));
                            }
                            32 => {
                                ctx.set_zoom_factor(1.0);
                                self.app.dock.cfg.text_size = 15;
                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(760., 492.)));
                                s.chat.drafts.clear(&s.chat.current);
                                click(&mut self.events, "qa_discussions")
                            }
                            33 => {
                                assert_eq!(
                                    s.chat.desk.page,
                                    controller::planner::Shelf::Discussion
                                );
                                s.chat.desk.filter = "палитру".into();
                                *s.chat.drafts.text(&s.chat.current) = "Проверю сроки".into();
                            }
                            34 => click(&mut self.events, "qa_discussion_row"),
                            35 => {
                                assert!(matches!(s.chat.panel, controller::Panel::Thread(_)));
                                assert!(s.chat.results.len() >= 3);
                                assert!(matches!(s.chat.panel, controller::Panel::Thread(_)));
                                assert_eq!(s.chat.drafts.get(&s.chat.current), "Проверю сроки");
                                click(&mut self.events, "qa_all")
                            }
                            36 => {
                                assert_eq!(s.chat.drafts.get(&s.chat.current), "Проверю сроки");
                                s.chat.drafts.clear(&s.chat.current);
                                click(&mut self.events, "qa_manage")
                            }
                            37 => {
                                click(&mut self.events, "qa_add");
                                self.phase = 80;
                            }
                            81 => click(&mut self.events, "qa_make"),
                            82 => {
                                click(&mut self.events, "qa_folder_title");
                                self.events
                                    .push_back(vec![Event::Text("Рабочие диалоги".into())]);
                                click(&mut self.events, "qa_include");
                            }
                            83 => click(&mut self.events, "qa_dm_rule"),
                            84 => click(&mut self.events, "qa_picked"),
                            85 => click(&mut self.events, "qa_except"),
                            86 => click(&mut self.events, "qa_mute_rule"),
                            87 => {
                                click(&mut self.events, "qa_picked");
                                self.phase = 37;
                            }

                            38 => {
                                self.events.push_back(esc());
                                self.events.push_back(vec![]);
                                self.events.push_back(vec![]);
                                self.events.push_back(esc());
                                self.app.dock.cfg.avatars = true;
                                self.app.dock.cfg.narrow_folders = true;
                            }
                            39 => {
                                self.app.dock.cfg.avatars = false;
                                self.app.dock.cfg.narrow_folders = false;
                                ctx.data_mut(|d| d.insert_temp(Id::new("qa_many"), true));
                            }
                            40 => click(&mut self.events, "qa_all"),
                            41 => {
                                let at = |key: &str| {
                                    ctx.data(|d| d.get_temp::<Rect>(Id::new(key)))
                                        .unwrap()
                                        .center()
                                };
                                let from = at("qa_channel");
                                let to = at("qa_smart");
                                println!("drag {from:?} > {to:?}");
                                let pointer = |pos, pressed| Event::PointerButton {
                                    pos,
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Modifiers::NONE,
                                };
                                self.events.push_back(vec![
                                    Event::PointerMoved(from),
                                    pointer(from, true),
                                ]);
                                self.events
                                    .push_back(vec![Event::PointerMoved(from - vec2(40., 0.))]);
                                self.events.push_back(vec![Event::PointerMoved(to)]);
                                self.events.push_back(vec![pointer(to, false)]);
                                self.events.push_back(vec![Event::PointerGone]);
                            }
                            42 => {
                                assert_eq!(
                                    ctx.data(|d| d.get_temp::<usize>(Id::new("qa_included"))),
                                    Some(1)
                                );
                                click(&mut self.events, "qa_smart");
                            }
                            43 => {
                                let p = ctx.pixels_per_point();
                                let pos = pos2(191., 204.);
                                ctx.data_mut(|d| {
                                    d.insert_temp(
                                        Id::new("folder-title"),
                                        img.region(
                                            &Rect::from_min_max(pos2(110., 50.), pos2(282., 91.)),
                                            Some(p),
                                        )
                                        .pixels,
                                    )
                                });
                                self.events.push_back(vec![
                                    Event::PointerMoved(pos),
                                    Event::MouseWheel {
                                        unit: MouseWheelUnit::Point,
                                        delta: vec2(0., -180.),
                                        modifiers: Modifiers::NONE,
                                    },
                                ]);
                                self.phase = 123
                            }
                            124 => {
                                self.events.push_back(vec![Event::PointerGone]);
                                self.events.push_back(key(Key::K, Modifiers::CTRL));
                            }
                            125 => {
                                assert!(s.chat.lookup.active);
                                self.events.push_back(esc());
                            }
                            126 => {
                                assert!(!s.chat.lookup.active);
                                let p = ctx.pixels_per_point();
                                assert!(
                                    ctx.data(
                                        |d| d.get_temp::<Vec<Color32>>(Id::new("folder-title"))
                                    )
                                    .unwrap()
                                        == img
                                            .region(
                                                &Rect::from_min_max(
                                                    pos2(110., 50.),
                                                    pos2(282., 91.)
                                                ),
                                                Some(p)
                                            )
                                            .pixels,
                                    "changed folder title"
                                );
                                println!("PASS restored smart folder after lookup");
                                self.phase = 43;
                                click(&mut self.events, "qa_all");
                                scene(s, 1);
                            }
                            44 => {
                                scene(s, 2);
                            }
                            45 => {
                                scene(s, 3);
                            }
                            46 => {
                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(785., 640.)));
                                scene(s, 1);
                            }
                            47 => {
                                self.app.dock.cfg.classic_nav = true;
                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                                    1180., 740.,
                                )));
                            }
                            48 => {
                                self.app.dock.cfg.classic_nav = false;
                                ctx.set_zoom_factor(1.);
                                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                                    1230., 800.,
                                )));
                                self.events.push_back(key(Key::K, Modifiers::CTRL));
                            }
                            49 => {
                                assert!(s.chat.lookup.active);
                                self.events.push_back(vec![Event::Text(
                                    std::env::var("FLOW_NEW_NAME").unwrap(),
                                )]);
                            }
                            50 => {
                                let u = s.chat.lookup.people.first().expect("server search failed");
                                assert_eq!(u.username, std::env::var("FLOW_NEW_EMPLOYEE").unwrap());
                                assert!(
                                    !s.chat
                                        .channels
                                        .iter()
                                        .any(|ch| ch.peer(&s.chat.me.id) == Some(&u.id))
                                );
                                click(&mut self.events, "qa_newuser");
                            }
                            51 => {
                                assert!(!s.chat.lookup.active);
                            }
                            52 => {
                                let peer = s.chat.active().unwrap().peer(&s.chat.me.id).unwrap();
                                assert_eq!(
                                    s.chat.users[peer].username,
                                    std::env::var("FLOW_NEW_EMPLOYEE").unwrap()
                                );
                                println!("Ctrl+K search -> previously absent DM passed");
                                *s.chat.drafts.text(&s.chat.current) =
                                    "Добрый день! Напоминаю про обновление серверов.".into();
                                self.events.push_back(esc());
                            }
                            53 => {
                                assert!(s.chat.parked_chat);
                                s.open(s.chat.current.clone());
                                assert!(!s.chat.parked_chat);
                                assert!(s.chat.drafts.has(&s.chat.current));
                                s.chat.plan(true, String::new(), s.chat.current.clone());
                            }
                            54 => click(&mut self.events, "qa_calendar"),
                            55 => self.events.push_back(esc()),
                            56 => {
                                assert!(s.chat.desk.dialog.is_some());
                                self.events.push_back(esc());
                            }
                            57 => {
                                assert!(s.chat.desk.dialog.is_none());
                                s.shelf(controller::planner::Shelf::Scheduled);
                            }
                            58 => {
                                s.dismiss();
                                click(&mut self.events, "qa_teams");
                            }
                            59 => {
                                self.events.push_back(esc());
                            }
                            60 => {
                                click(&mut self.events, "qa_me");
                            }
                            61 => self.events.push_back(esc()),
                            62 => {
                                s.collection(controller::Panel::Settings);
                                self.app.dock.cfg.preview_mode = Some(0);
                            }
                            63 => click(&mut self.events, "qa_alerts"),
                            64 => self.events.push_back(esc()),
                            65 => {
                                assert!(matches!(s.chat.panel, controller::Panel::Settings));
                                click(&mut self.events, "qa_about");
                                self.phase = 160;
                            }
                            161 => {
                                self.events.push_back(esc());
                            }
                            162 => {
                                self.phase = 65;
                                self.events.push_back(esc());
                            }
                            66 => {
                                assert!(matches!(s.chat.panel, controller::Panel::Closed));
                                let a = s.api.clone().unwrap();
                                let u = s.chat.me.id.clone();
                                let team = s.chat.team.clone();
                                let (ch,root)=s.rt.block_on(async move{
 let ch=a.command(&team,&u,&matterflow::model::Command::Create("План выпуска".into(),format!("thread-{:08x}",rand::random::<u32>()),true)).await.unwrap().unwrap();
 let key=||format!("{u}:{:016x}",rand::random::<u64>());
 let r=a.send(&ch.id,"Обновление клиентского приложения. Здесь собираем замечания по навигации и поиску.",&key(),"").await.unwrap();
 (ch,r.id)
 });
                                s.chat.channels.insert(0, ch.clone());
                                s.open(ch.id.clone());
                                s.thread(root.clone());
                                self.phase = 109;
                            }
                            110 => {
                                let controller::Panel::Thread(root) = s.chat.panel.clone() else {
                                    panic!()
                                };
                                let slot = controller::slot(&s.chat.current, &root);
                                assert!(s.chat.valid_slot(&slot));
                                click(&mut self.events, "qa_composer");
                                self.events
                                    .push_back(vec![Event::Text("Общая заметка".into())]);
                                click(&mut self.events, "qa_reply");
                                self.events.push_back(vec![Event::Text(
                                    "Проверка внутри обсуждения".into(),
                                )]);
                            }
                            111 => {
                                let controller::Panel::Thread(root) = s.chat.panel.clone() else {
                                    panic!()
                                };
                                assert_eq!(s.chat.drafts.get(&s.chat.current), "Общая заметка");
                                assert_eq!(
                                    s.chat.drafts.get(&controller::slot(&s.chat.current, &root)),
                                    "Проверка внутри обсуждения"
                                );
                                self.events.push_back(key(Key::Enter, Modifiers::NONE));
                                click(&mut self.events, "qa_composer");
                                self.events.push_back(key(Key::Enter, Modifiers::NONE));
                            }
                            112 => {
                                let controller::Panel::Thread(root) = s.chat.panel.clone() else {
                                    panic!()
                                };
                                let a = s.api.clone().unwrap();
                                let ch = s.chat.current.clone();
                                let u = s.chat.me.id.clone();
                                s.rt.block_on(async {
                                    let list = a.history(&ch, None).await.unwrap();
                                    assert!(list.iter().any(|p| p.message == "Общая заметка"
                                        && p.channel_id == ch
                                        && p.root_id.is_empty()));
                                    assert!(a.thread_page(&root, None).await.unwrap().iter().any(
                                        |p| p.message == "Проверка внутри обсуждения"
                                            && p.channel_id == ch
                                            && p.root_id == root
                                    ));
                                    println!("PASS simultaneous channel and thread recipients");
                                    for i in 1..=68 {
                                        a.send(
                                            &ch,
                                            &format!("Проверка навигации. Шаг {i}"),
                                            &format!("{u}:{:016x}", rand::random::<u64>()),
                                            &root,
                                        )
                                        .await
                                        .unwrap();
                                    }
                                });
                                s.thread(root);
                            }
                            113 => {
                                assert!(s.chat.extra.more_thread);
                                click(&mut self.events, "qa_thread_search");
                                self.events
                                    .push_back(vec![Event::Text("внутри обсуждения".into())]);
                            }
                            114 => {
                                assert!(s.chat.thread_ui.hits.is_empty());
                                click(&mut self.events, "qa_more_thread");
                            }
                            115 => {
                                assert_eq!(s.chat.thread_ui.hits.len(), 1);
                                assert!(!s.chat.extra.more_thread);
                                println!("PASS full 69 reply search, old context");
                                s.chat.thread_ui.author = s.chat.me.username.clone();
                                s.chat.thread_ui.query.clear();
                                self.phase = 126
                            }
                            127 => {
                                assert_eq!(s.chat.thread_ui.hits.len(), 70);
                                println!("PASS participant search");
                                self.events.push_back(esc());
                                self.phase = 115;
                            }
                            116 => {
                                assert!(matches!(s.chat.panel, controller::Panel::Thread(_)));
                                assert!(!s.chat.thread_ui.search);
                                s.chat.thread_ui.expanded = true;
                            }
                            117 => {
                                s.chat.thread_ui.detached = true;
                            }
                            118 => {
                                assert!(s.chat.thread_ui.detached);
                                s.dismiss();
                                let at = |key: &str| {
                                    ctx.data(|d| d.get_temp::<Rect>(Id::new(key)))
                                        .unwrap()
                                        .center()
                                };
                                let from = at("qa_smart");
                                // The midpoint is the boundary between dropping before and after.
                                let target = ctx.data(|d| d.get_temp::<Rect>(Id::new("qa_discussions"))).unwrap();
                                let to = target.center() - vec2(0., target.height() * 0.25);
                                assert!(from.y > target.center().y);
                                ctx.data_mut(|d| {
                                    d.insert_temp(Id::new("target-before-animation"), to)
                                });
                                let pointer = |pos, pressed| Event::PointerButton {
                                    pos,
                                    button: PointerButton::Primary,
                                    pressed,
                                    modifiers: Modifiers::NONE,
                                };
                                self.events.push_back(vec![
                                    Event::PointerMoved(from),
                                    pointer(from, true),
                                ]);
                                self.events
                                    .push_back(vec![Event::PointerMoved(from - vec2(0., 14.))]);
                                self.events.push_back(vec![Event::PointerMoved(to)]);
                            }
                            119 => {
                                let to = ctx
                                    .data(|d| {
                                        d.get_temp::<Pos2>(Id::new("target-before-animation"))
                                    })
                                    .unwrap();
                                self.events.push_back(vec![Event::PointerButton {
                                    pos: to,
                                    button: PointerButton::Primary,
                                    pressed: false,
                                    modifiers: Modifiers::NONE,
                                }]);
                                self.events.push_back(vec![Event::PointerGone]);
                            }
                            120 => {
                                let at = |key: &str| {
                                    ctx.data(|d| d.get_temp::<Rect>(Id::new(key)))
                                        .unwrap()
                                        .center()
                                };
                                assert!(at("qa_smart").y < at("qa_discussions").y);
                                assert!(at("qa_all").y < at("qa_smart").y);
                                println!("PASS rail reorder");
                                self.phase = 66;

                                assert!(matches!(s.chat.panel, controller::Panel::Closed));
                                s.logout(None);
                            }

                            _ => ctx.send_viewport_cmd(ViewportCommand::Close),
                        }
                    }
                }
                self.phase += 1;
                self.at = Instant::now();
            }
            return;
        }
        if self.at.elapsed() < Duration::from_millis(670) || s.form.busy {
            return;
        }
        if self.phase == 9 && self.at.elapsed() < Duration::from_secs(2) {
            return;
        }
        if self.phase == 2 {
            if s.chat.teams.is_empty() || s.chat.listing || s.chat.loading || !s.chat.online {
                return;
            }
            let id = s
                .chat
                .teams
                .iter()
                .find(|t| t.name == "flowlab")
                .unwrap()
                .id
                .clone();
            if s.chat.team != id {
                s.team(id);
                self.at = Instant::now();
                return;
            }
            let channel = s
                .chat
                .channels
                .iter()
                .find(|c| c.name == "design")
                .unwrap()
                .id
                .clone();
            if s.chat.current != channel {
                s.open(channel);
                self.at = Instant::now();
                return;
            }
            if s.chat.users.len() < 2 {
                return;
            }
        }
        if self.phase == 2 && s.chat.filter.is_empty() {
            s.chat.filter = s
                .chat
                .channels
                .iter()
                .find(|c| {
                    c.peer(&s.chat.me.id)
                        .and_then(|id| s.chat.users.get(id))
                        .is_some_and(|u| u.username == "flowivan")
                })
                .unwrap()
                .name
                .clone();
            self.at = Instant::now();
            return;
        }
        if self.phase == 3 && !s.chat.filter.is_empty() {
            s.chat.filter.clear();
            self.at = Instant::now();
            return;
        }
        if !self.events.is_empty() || s.running("panel") || s.chat.loading || s.chat.listing {
            return;
        }
        if self.phase == 112 && (s.running("thread-send") || s.running("send")) {
            return;
        }
        if self.phase == 17 && self.at.elapsed() < Duration::from_secs(2) {
            return;
        }
        if matches!(self.phase, 13 | 50) && s.looking() {
            return;
        }
        if self.phase == 50 && (s.running("directory-people") || s.chat.desk.search_at.is_some()) {
            return;
        }
        if self.phase == 67 {
            assert!(s.api.is_none());
            assert!(!s.remote_logout_failed);
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        self.waiting = true;
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
    }
}
fn main() -> eframe::Result {
    // Compile-check the desktop entry points without binding this fixture to the installed client.
    let _ = (ui::paste_hook, ui::protocol::launch);
    let start = Instant::now();
    let options = eframe::NativeOptions {
        centered: true,
        viewport: ViewportBuilder::default().with_inner_size([1180., 750.]),
        ..Default::default()
    };
    eframe::run_native(
        "MatterFlow · local QA",
        options,
        Box::new(move |cc| {
            Ok(Box::new(Check {
                app: ui::App::new(&cc.egui_ctx, false),
                phase: 0,
                start,
                at: start,
                waiting: false,
                typed: false,
                events: Default::default(),
            }))
        }),
    )
}
// Layout-only stress cases are in memory. All server traffic uses the isolated lab.
fn scene(s: &mut controller::Controller, case: u8) {
    use matterflow::model::*;
    let c = &mut s.chat;
    let author = c
        .users
        .values()
        .find(|u| u.username == "flowivan")
        .unwrap()
        .id
        .clone();
    let now = jiff::Timestamp::now().as_millisecond() - 600000;
    let mut rows = vec![];
    let post = |i: i64, own: bool, text: &str| Post {
        id: format!("local-{i}"),
        channel_id: c.current.clone(),
        user_id: if own { c.me.id.clone() } else { author.clone() },
        message: text.into(),
        create_at: now + i * 40000,
        update_at: now + i * 40000,
        ..Default::default()
    };
    let image = |id: &str, w, h| FileInfo {
        id: id.into(),
        mime_type: "image/png".into(),
        width: w,
        height: h,
        name: "Образец.png".into(),
        ..Default::default()
    };
    match case {
        1 => {
            rows.push(post(0, false, "Привет!"));
            rows.push(post(1, false, "Проверил макет"));
            rows.push(post(2, false, "Всё готово."));
            rows.push(post(3, true, "Ок"));
            rows.push(post(4, true, "Спасибо!"));
            let mut p = post(5, false, "Встречаемся в 15:00?");
            p.reply_count = 14;
            let mut reactions = Vec::new();
            for (i, key) in [
                "+1",
                "heart",
                "rocket",
                "fire",
                "eyes",
                "tada",
                "coffee",
                "bulb",
                "zap",
                "sparkles",
                "house",
                "white_check_mark",
                "globe_with_meridians",
                "smile",
                "wave",
                "100",
                "flowcircle",
            ]
            .into_iter()
            .enumerate()
            {
                for n in 0..if i == 0 { 1248 } else { i % 3 + 1 } {
                    reactions.push(Reaction {
                        emoji_name: key.into(),
                        user_id: if n == 0 && i % 3 == 0 {
                            c.me.id.clone()
                        } else {
                            format!("qa{n}")
                        },
                        post_id: p.id.clone(),
                    })
                }
            }
            p.metadata = Some(Metadata {
                reactions: Some(reactions),
                ..Default::default()
            });
            rows.push(p);
            let mut p = post(6, true, "Да");
            p.metadata = Some(Metadata {
                reactions: Some(vec![Reaction {
                    emoji_name: "heart".into(),
                    user_id: author.clone(),
                    post_id: p.id.clone(),
                }]),
                ..Default::default()
            });
            rows.push(p);
        }
        2 => {
            let mut p = post(1, false, "");
            p.metadata = Some(Metadata {
                files: Some(vec![image("case-small", 54, 44)]),
                ..Default::default()
            });
            rows.push(p);
            let mut p = post(2, true, "");
            p.metadata = Some(Metadata {
                files: Some(vec![image("case-wide", 1920, 1080)]),
                ..Default::default()
            });
            rows.push(p);
            let mut p = post(3, false, "");
            p.metadata = Some(Metadata {
                files: Some(vec![
                    image("case-square", 96, 96),
                    image("case-small", 54, 44),
                    image("case-wide", 1920, 1080),
                ]),
                ..Default::default()
            });
            rows.push(p);
        }
        _ => {
            let mut p = post(1, false, "Название канала изменено на «Дизайн»");
            p.kind = "system_header_change".into();
            rows.push(p);
            rows.push(post(2,false,"Сегодня заканчиваем перенос общего компонента. Проверьте узкие окна и тёмную тему. Особенно важны сообщения с несколькими вложениями, таблицами, ссылками и длинными идентификаторами. После проверки добавьте результат в обсуждение."));
            rows.push(post(
                3,
                false,
                "```rust\nfn fits(width: f32, limit: f32) -> bool {\n    width <= limit\n}\n```",
            ));
            rows.push(post(4,true,"| Окно | Ширина | Статус |\n| --- | --- | --- |\n| Основное | 1220 | Готово |\n| Узкое | 780 | Проверяем |"));
        }
    }
    c.feed = Default::default();
    c.feed.page(rows);
    c.epoch += 1;
    c.extra.unread = 0;
    c.feed.before = None;
    c.go_end = true;
}
