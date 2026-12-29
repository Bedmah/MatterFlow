//! Opt-in local QA. Routes egui input through the real main and immediate thread viewports.
#[path = "../src/controller.rs"]
mod controller;
#[path = "../assets/mark.rs"]
mod mark;
#[path = "../src/tray_loop.rs"]
mod tray_loop;
#[path = "../src/ui/mod.rs"]
mod ui;
use eframe::egui::*;
use jiff::Timestamp;
use matterflow::{api::Api, model::Command, status::Status};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
const SITE: &str = "http://127.0.0.1:18065";
type Queue = Arc<Mutex<VecDeque<(ViewportId, Vec<Event>)>>>;
struct Input(Queue);
impl Plugin for Input {
    fn debug_name(&self) -> &'static str {
        "Fixture input"
    }
    fn input_hook(&mut self, raw: &mut RawInput) {
        let mut q = self.0.lock().unwrap();
        if q.front().is_some_and(|(id, _)| *id == raw.viewport_id) {
            raw.focused = true;
            raw.events.extend(q.pop_front().unwrap().1);
        }
    }
}
fn click(ctx: &Context, q: &Queue, id: ViewportId, key: &str) {
    mouse(ctx, q, id, key, PointerButton::Primary)
}
fn mouse(ctx: &Context, q: &Queue, id: ViewportId, key: &str, button: PointerButton) {
    let pos = ctx
        .data(|d| d.get_temp::<Rect>(Id::new(key)))
        .unwrap_or_else(|| panic!("missing {key}"))
        .center();
    for pressed in [true, false] {
        q.lock().unwrap().push_back((
            id,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        ))
    }
}
fn key(q: &Queue, id: ViewportId, key: Key) {
    for pressed in [true, false] {
        q.lock().unwrap().push_back((
            id,
            vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        ))
    }
}
fn ctrl(q: &Queue, key: Key) {
    let mods = Modifiers::CTRL | Modifiers::COMMAND;
    q.lock().unwrap().push_back((
        ViewportId::ROOT,
        [true, false]
            .into_iter()
            .map(|pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: mods,
            })
            .collect(),
    ));
}
struct Check {
    edited: String,
    child: String,
    app: ui::App,
    q: Queue,
    start: Instant,
    at: Instant,
    phase: u16,
    round: u8,
    out: PathBuf,
    snap: Option<String>,
    peer: Option<(Api, String)>,
    room: String,
    root: String,
    other: String,
    tag: String,
}
impl Check {
    fn capture(&mut self, ctx: &Context, label: &str) {
        self.snap = Some(label.into());
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
    }
    fn step(&mut self, n: u16) {
        self.phase = n;
        self.at = Instant::now();
        println!("step {n}")
    }
}
impl eframe::App for Check {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.app.render_native(ctx, frame);
        if std::env::var_os("FLOW_TRAY_CHECK").is_some() {
            if self.app.upgrade.captured.is_some() {
                println!("browser {:?}", self.app.upgrade.captured.take());
            }
            if self.start.elapsed().as_secs() > 150 {
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
            ctx.request_repaint_after(Duration::from_secs(1));
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(32));
        assert!(
            self.start.elapsed().as_secs() < 210 && self.at.elapsed().as_secs() < 23,
            "timeout {}",
            self.phase
        );
        if let Some(name) = &self.snap {
            if let Some(img) = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            }) {
                let mut enc = png::Encoder::new(
                    std::fs::File::create(self.out.join(format!("{name}.png"))).unwrap(),
                    img.width() as u32,
                    img.height() as u32,
                );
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
                self.snap = None;
            }
            return;
        }
        if !self.q.lock().unwrap().is_empty() {
            return;
        }
        if self.at.elapsed() < Duration::from_millis(290) {
            return;
        }
        let s = &mut self.app.state;
        if let Some(e) = s.error {
            panic!("stage {}: {e:?}", self.phase)
        }
        let main = ViewportId::ROOT;
        let q = &self.q;
        let r = self.round;
        let detached = r >= 4;
        let button = r % 2 == 1;
        let thread_first = r & 2 != 0;
        let native_slot = s.slot;
        let view = |reply| {
            if reply && detached {
                ViewportId::from_hash_of(("thread-window", native_slot))
            } else {
                main
            }
        };
        let slot = |reply| controller::slot(&self.room, if reply { &self.root } else { "" });
        let label = |reply| format!("{}-{r}-{}", self.tag, if reply { "thread" } else { "room" });
        let file = |reply| self.out.join(format!("{}.txt", label(reply)));
        let verify = |reply| {
            let k = slot(reply);
            assert_eq!(s.chat.drafts.get(&k), label(reply));
            assert_eq!(s.chat.attached[&k].len(), 1);
            assert_eq!(s.chat.attached[&k][0].path, file(reply));
        };
        let send = |reply| {
            if button {
                click(
                    ctx,
                    q,
                    view(reply),
                    if reply {
                        "qa_send_reply"
                    } else {
                        "qa_send_room"
                    },
                )
            } else {
                click(
                    ctx,
                    q,
                    view(reply),
                    if reply { "qa_reply" } else { "qa_composer" },
                );
                key(q, view(reply), Key::Enter)
            }
        };
        let observed = || {
            self.peer
                .as_ref()
                .and_then(|(_, id)| s.chat.users.get(id))
                .and_then(|u| Status::read(u, Timestamp::now()))
        };
        let set = |icon: &str, seconds: i64| {
            let (api, id) = self.peer.as_ref().unwrap();
            let v=(!icon.is_empty()).then(||serde_json::json!({"emoji":icon,"text":"В отпуске","duration":"date_and_time","expires_at":Timestamp::from_second(Timestamp::now().as_second()+seconds).unwrap().to_string()}));
            s.rt.block_on(api.command("", id, &Command::Custom(v)))
                .unwrap();
        };
        match self.phase {
            0 => {
                self.capture(ctx, "welcome");
                self.step(1)
            }
            1 => {
                click(ctx, q, main, "qa_setup_web");
                self.step(2)
            }
            2 => {
                self.capture(ctx, "connect-web");
                self.step(3)
            }
            3 => {
                key(q, main, Key::Escape);
                self.step(4)
            }
            4 => {
                click(ctx, q, main, "qa_setup_mm");
                self.step(5)
            }
            5 => {
                assert!(!self.app.dock.welcome);
                self.capture(ctx, "connect-mm");
                self.step(6)
            }
            6 => {
                s.form.address = SITE.into();
                s.probe();
                self.step(7)
            }
            7 => {
                if s.form.busy {
                    return;
                }
                s.form.name = "flowanna".into();
                s.form.password = std::env::var("FLOW_TEST_PASSWORD").unwrap().into();
                s.login();
                self.step(8)
            }
            8 => {
                if !s.chat.online || s.chat.loading || s.chat.listing || s.chat.teams.is_empty() {
                    return;
                }
                let team = s
                    .chat
                    .teams
                    .iter()
                    .find(|t| t.name == "flowlab")
                    .unwrap()
                    .id
                    .clone();
                if s.chat.team != team {
                    s.team(team);
                    return;
                }
                let Some(room) = s
                    .chat
                    .channels
                    .iter()
                    .find(|c| c.name == "design")
                    .map(|c| c.id.clone())
                else {
                    return;
                };
                if s.chat.current != room {
                    s.open(room);
                    return;
                }
                self.other = s
                    .chat
                    .channels
                    .iter()
                    .find(|c| c.id != room && c.kind == "O")
                    .unwrap()
                    .id
                    .clone();
                self.room = room;
                let (api, u) =
                    s.rt.block_on(Api::new(SITE).unwrap().login(
                        "flowivan",
                        &std::env::var("FLOW_TEST_PASSWORD").unwrap(),
                        "",
                    ))
                    .unwrap();
                let root =
                    s.rt.block_on(api.send(
                        &self.room,
                        "Проверка адресации и статуса",
                        &format!("{}-root", self.tag),
                        "",
                    ))
                    .unwrap();
                self.root = root.id;
                self.child =
                    s.rt.block_on(api.send(
                        &self.room,
                        "Ответ в обсуждении",
                        &format!("{}-child", self.tag),
                        &self.root,
                    ))
                    .unwrap()
                    .id;
                self.peer = Some((api, u.id));
                self.step(9)
            }
            9 => {
                set("coffee", 600);
                self.step(10)
            }
            10 => {
                if !observed().is_some_and(|a| a.emoji == "coffee" && a.text == "В отпуске")
                {
                    return;
                }
                set("qa_beach", 3600);
                self.step(11)
            }
            11 => {
                if !observed().is_some_and(|a| a.emoji == "qa_beach") {
                    return;
                }
                let Some(rect) = ctx.data(|d| d.get_temp::<Rect>(Id::new("qa_beach"))) else {
                    return;
                };
                println!("hover {rect:?}");
                q.lock()
                    .unwrap()
                    .push_back((main, vec![Event::PointerMoved(rect.center())]));
                self.app.upgrade.fixture();
                self.step(12)
            }
            12 => {
                println!(
                    "hint {:?} position {:?}",
                    ctx.data(|d| d.get_temp::<bool>(Id::new("qa_hint"))),
                    ctx.pointer_hover_pos()
                );
                self.capture(ctx, "status-update");
                self.step(13)
            }
            13 => {
                click(ctx, q, main, "qa_upgrade");
                self.step(1014)
            }
            1014 => {
                click(ctx, q, main, "qa_upgrade_github");
                self.step(14)
            }
            14 => {
                assert_eq!(
                    self.app.upgrade.captured.as_deref(),
                    Some(format!(
                        "https://github.com/Bedmah/MatterFlow/releases/tag/v{}.{}.{}",
                        env!("CARGO_PKG_VERSION_MAJOR"),
                        env!("CARGO_PKG_VERSION_MINOR"),
                        env!("CARGO_PKG_VERSION_PATCH").parse::<u64>().unwrap() + 1,
                    ).as_str())
                );
                set("", 0);
                self.step(15)
            }
            15 => {
                if observed().is_some() {
                    return;
                }
                set("calendar", 4);
                self.step(16)
            }
            16 => {
                if observed().is_none() {
                    return;
                }
                self.step(17)
            }
            17 => {
                if observed().is_some() {
                    return;
                }
                println!("PASS external set replace clear expiry and URL");
                s.command(Command::Custom(Some(
                    serde_json::json!({"emoji":"coffee","text":"Перерыв","duration":""}),
                )));
                self.step(18)
            }
            18 => {
                if s.running("command") {
                    return;
                }
                let (api, _) = self.peer.as_ref().unwrap();
                let me =
                    s.rt.block_on(api.profiles(std::slice::from_ref(&s.chat.me.id)))
                        .unwrap()
                        .pop()
                        .unwrap();
                assert_eq!(Status::read(&me, Timestamp::now()).unwrap().text, "Перерыв");
                set("qa_beach", 3600);
                s.command(Command::Custom(None));
                println!("PASS status via MatterFlow read by peer");
                mouse(ctx, q, main, "qa_post", PointerButton::Secondary);
                self.step(31)
            }
            31 => {
                self.capture(ctx, "post-menu");
                self.step(32)
            }
            32 => {
                click(ctx, q, main, "qa_quote");
                self.step(33)
            }
            33 => {
                assert_eq!(s.chat.drafts.1.get(&self.room), Some(&self.root));
                click(ctx, q, main, "qa_composer");
                q.lock().unwrap().push_back((main,vec![Event::Paste("Согласен, давайте обсудим после встречи.\nПроверим расписание и файлы.\nНачало в 13:26".into())]));
                self.step(34)
            }
            34 => {
                assert_eq!(s.chat.drafts.get(&self.room).lines().count(), 3);
                self.capture(ctx, "quote-before");
                self.step(35)
            }
            35 => {
                mouse(ctx, q, main, "qa_composer", PointerButton::Secondary);
                self.step(36)
            }
            36 => {
                self.capture(ctx, "editor-menu");
                self.step(37)
            }
            37 => {
                key(q, main, Key::Escape);
                self.step(38)
            }
            38 => {
                s.chat.plan(true, String::new(), s.chat.current.clone());
                let d = s.chat.desk.dialog.as_mut().unwrap();
                d.date = jiff::Zoned::now()
                    .date()
                    .tomorrow()
                    .unwrap()
                    .strftime("%d.%m.%Y")
                    .to_string();
                d.time = "13:26".into();
                self.step(39)
            }
            39 => {
                click(ctx, q, main, "qa_time");
                self.step(40)
            }
            40 => {
                let d = s.chat.desk.dialog.as_ref().unwrap();
                assert_eq!(d.picker, 2);
                assert_eq!(d.time, "13:26");
                self.capture(ctx, "schedule");
                self.step(41)
            }
            41 => {
                let rect = ctx
                    .data(|d| d.get_temp::<Rect>(Id::new("qa_time")))
                    .unwrap();
                q.lock().unwrap().push_back((
                    main,
                    vec![
                        Event::PointerMoved(rect.center() - vec2(80., -84.)),
                        Event::MouseWheel {
                            unit: MouseWheelUnit::Point,
                            delta: vec2(0., -1800.),
                            modifiers: Modifiers::NONE,
                        },
                    ],
                ));
                self.step(42)
            }
            42 => {
                self.capture(ctx, "schedule-end");
                self.step(43)
            }
            43 => {
                click(ctx, q, main, "qa_last_time");
                self.step(44)
            }
            44 => {
                let d = s.chat.desk.dialog.as_ref().unwrap();
                assert_eq!(d.time, "23:45");
                assert_eq!(d.picker, 0);
                click(ctx, q, main, "qa_calendar");
                self.step(45)
            }
            45 => {
                assert_eq!(s.chat.desk.dialog.as_ref().unwrap().picker, 1);
                self.capture(ctx, "calendar");
                self.step(46)
            }
            46 => {
                key(q, main, Key::Escape);
                self.step(47)
            }
            47 => {
                assert_eq!(s.chat.desk.dialog.as_ref().unwrap().picker, 0);
                key(q, main, Key::Escape);
                self.step(48)
            }
            48 => {
                assert!(s.chat.desk.dialog.is_none());
                assert_eq!(s.chat.drafts.get(&self.room).lines().count(), 3);
                assert_eq!(s.chat.drafts.1[&self.room], self.root);
                click(ctx, q, main, "qa_send_room");
                self.step(49)
            }
            49 => {
                if !s.chat.outbox.is_empty() {
                    return;
                }
                self.capture(ctx, "quote-after");
                self.step(50)
            }
            50 => {
                mouse(ctx, q, main, "qa_my_post", PointerButton::Secondary);
                self.step(51)
            }
            51 => {
                click(ctx, q, main, "qa_edit");
                self.step(52)
            }
            52 => {
                assert!(
                    s.chat
                        .edit
                        .as_ref()
                        .is_some_and(|(_, body)| body.starts_with("> "))
                );
                self.capture(ctx, "edit");
                self.step(53)
            }
            53 => {
                self.edited = s.chat.edit.as_ref().unwrap().0.clone();
                click(ctx, q, main, "qa_edit_field");
                ctrl(q, Key::A);
                q.lock()
                    .unwrap()
                    .push_back((main, vec![Event::Paste("Обсудим после встречи".into())]));
                self.step(54)
            }
            54 => {
                assert!(
                    s.chat
                        .edit
                        .as_ref()
                        .unwrap()
                        .1
                        .ends_with("Обсудим после встречи")
                );
                ctrl(q, Key::A);
                ctrl(q, Key::B);
                self.step(55)
            }
            55 => {
                assert!(
                    s.chat
                        .edit
                        .as_ref()
                        .unwrap()
                        .1
                        .ends_with("**Обсудим после встречи**")
                );
                ctrl(q, Key::Z);
                self.step(56)
            }
            56 => {
                assert!(
                    s.chat
                        .edit
                        .as_ref()
                        .unwrap()
                        .1
                        .ends_with("Обсудим после встречи")
                );
                ctrl(q, Key::Enter);
                self.step(57)
            }
            57 => {
                if s.running("change") {
                    return;
                }
                assert!(s.chat.edit.is_none());
                let api = &self.peer.as_ref().unwrap().0;
                let post = s.rt.block_on(api.get_post(&self.edited)).unwrap();
                assert_eq!(
                    post.message,
                    s.chat
                        .outgoing(SITE, Some(&self.root), "Обсудим после встречи")
                        .unwrap()
                );
                println!(
                    "PASS quote edit original id, Ctrl+B and undo, exact time, end, calendar, both menus, escape"
                );
                self.step(60)
            }
            60 | 62 | 64 | 66 => {
                let index = usize::from((self.phase - 60) / 2);
                let rows = [1, 3, 8, 50][index];
                self.app.light = index % 2 == 0;
                let scale = [1., 1.25, 1.5, 2.][index];
                self.app.dock.cfg.interface_zoom =
                    (scale / ctx.native_pixels_per_point().unwrap_or(1.) * 100.).round() as i32;
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(if index == 2 {
                    vec2(740., 510.)
                } else {
                    vec2(1090., 710.)
                }));
                *s.chat.drafts.text(&self.room) = (1..=rows)
                    .map(|i| {
                        if i == 8 {
                            format!("{i}. https://example.invalid/{}", "длинныйпуть".repeat(12))
                        } else {
                            format!("{i}. Проверка переноса строк и выделения")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                ctx.memory_mut(|m| m.request_focus(Id::new(("compose", &self.room))));
                self.step(self.phase + 1)
            }
            61 | 63 | 65 | 67 => {
                let k = Id::new("qa_composer");
                let r = ctx.data(|d| d.get_temp::<Rect>(k)).unwrap();
                let bounds = ctx.content_rect();
                println!(
                    "dpi={:.2} bounds={bounds:?} field={r:?}",
                    ctx.pixels_per_point()
                );
                self.capture(ctx, &format!("layout-{}", self.phase));
                self.step(self.phase + 1)
            }
            68 => {
                ctx.set_zoom_factor(1.);
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(1180., 750.)));
                self.app.light = false;
                s.chat.drafts.clear(&self.room);
                self.step(19)
            }
            19 => {
                if s.chat.loading {
                    return;
                }
                s.thread(self.root.clone());
                s.chat.thread_ui.detached = detached;
                self.step(20)
            }
            20 => {
                if s.running("panel") {
                    return;
                }
                for reply in [false, true] {
                    if r % 2 == 1 {
                        s.chat.drafts.1.insert(
                            slot(reply),
                            if reply {
                                self.child.clone()
                            } else {
                                self.root.clone()
                            },
                        );
                    }
                    std::fs::write(file(reply), label(reply)).unwrap();
                    s.attach_to(slot(reply), file(reply));
                    click(
                        ctx,
                        q,
                        view(reply),
                        if reply { "qa_reply" } else { "qa_composer" },
                    );
                    q.lock()
                        .unwrap()
                        .push_back((view(reply), vec![Event::Text(label(reply))]));
                }
                self.step(21)
            }
            21 => {
                verify(false);
                verify(true);
                s.open(self.other.clone());
                self.step(22)
            }
            22 => {
                if s.chat.loading {
                    return;
                }
                s.global(false);
                self.step(23)
            }
            23 => {
                assert!(s.chat.lookup.active);
                key(q, main, Key::Escape);
                self.step(24)
            }
            24 => {
                assert!(!s.chat.lookup.active);
                s.open(self.room.clone());
                self.step(25)
            }
            25 => {
                if s.chat.loading {
                    return;
                }
                s.thread(self.root.clone());
                s.chat.thread_ui.detached = detached;
                self.step(26)
            }
            26 => {
                verify(false);
                verify(true);
                send(thread_first);
                self.step(27)
            }
            27 => {
                if !s.chat.outbox.is_empty() {
                    return;
                }
                assert!(s.chat.drafts.get(&slot(thread_first)).is_empty());
                verify(!thread_first);
                send(!thread_first);
                self.step(28)
            }
            28 => {
                if !s.chat.outbox.is_empty() {
                    return;
                }
                let (api, _) = self.peer.as_ref().unwrap();
                let posts = s.rt.block_on(api.history(&self.room, None)).unwrap();
                let replies = s.rt.block_on(api.thread(&self.root)).unwrap();
                for reply in [false, true] {
                    let mut all = posts
                        .iter()
                        .chain(&replies)
                        .filter(|p| {
                            p.message
                                == s.chat
                                    .outgoing(
                                        SITE,
                                        (r % 2 == 1).then_some(if reply {
                                            self.child.as_str()
                                        } else {
                                            self.root.as_str()
                                        }),
                                        &label(reply),
                                    )
                                    .unwrap()
                        })
                        .collect::<Vec<_>>();
                    all.sort_by_key(|p| &p.id);
                    all.dedup_by_key(|p| &p.id);
                    assert_eq!(all.len(), 1);
                    let post = all[0];
                    assert_eq!(post.user_id, s.chat.me.id);
                    assert_eq!(post.channel_id, self.room);
                    assert_eq!(post.root_id, if reply { &self.root } else { "" });
                    let ids = post.file_ids.as_ref().unwrap();
                    assert_eq!(ids.len(), 1);
                    assert_eq!(
                        s.rt.block_on(api.download(&ids[0])).unwrap(),
                        label(reply).as_bytes()
                    );
                }
                println!(
                    "PASS route {r} detached={detached} thread_first={thread_first} button={button} peer verified"
                );
                if r == 7 {
                    check_chats(s, self.peer.as_ref().unwrap(), &self.tag);
                    set("", 0);
                    lost_response(s, &self.room, &self.tag);
                    self.step(29)
                } else {
                    self.round += 1;
                    self.step(19)
                }
            }
            29 => {
                if !s.chat.outbox.is_empty() || s.running("send") {
                    return;
                }
                let (api, _) = self.peer.as_ref().unwrap();
                let posts = s.rt.block_on(api.history(&self.room, None)).unwrap();
                assert_eq!(
                    posts
                        .iter()
                        .filter(|p| p.message == format!("{}-disconnect", self.tag)
                            && p.user_id == s.chat.me.id
                            && p.root_id.is_empty())
                        .count(),
                    1
                );
                println!(
                    "PASS dropped HTTP response reconciled via WebSocket; peer found exactly one"
                );
                s.rt.block_on(api.logout()).unwrap();
                s.logout(None);
                self.step(30)
            }
            _ => {
                if s.form.busy {
                    return;
                }
                println!("PASS acceptance");
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
}
fn check_chats(s: &controller::Controller, peer: &(Api, String), tag: &str) {
    let api = s.api.as_ref().unwrap();
    let user = &s.chat.me.id;
    let (third, vera) =
        s.rt.block_on(Api::new(SITE).unwrap().login(
            "flowvera",
            &std::env::var("FLOW_TEST_PASSWORD").unwrap(),
            "",
        ))
        .unwrap();
    let dm = s.rt.block_on(api.direct(user, &peer.1)).unwrap();
    let group =
        s.rt.block_on(api.command(
            &s.chat.team,
            user,
            &Command::Group(vec![peer.1.clone(), vera.id]),
        ))
        .unwrap()
        .unwrap();
    for ch in [dm, group] {
        let post =
            s.rt.block_on(peer.0.send(
                &ch.id,
                "Обсуждение",
                &format!("{tag}-{}-source", ch.kind),
                "",
            ))
            .unwrap();
        let wire = s
            .chat
            .outgoing(SITE, Some(&post.id), "Одинаковый ответ")
            .unwrap();
        for n in 0..2 {
            let p =
                s.rt.block_on(api.send(&ch.id, &wire, &format!("{tag}-{}-{n}", ch.kind), ""))
                    .unwrap();
            assert!(p.root_id.is_empty() && p.channel_id == ch.id)
        }
        let rows = s.rt.block_on(peer.0.history(&ch.id, None)).unwrap();
        assert_eq!(
            rows.iter()
                .filter(|p| p.message == wire && p.user_id == *user)
                .count(),
            2
        );
        s.rt.block_on(peer.0.delete(&post.id)).unwrap();
        let result = s.rt.block_on(api.get_post(&post.id));
        assert!(result.is_err() || result.unwrap().delete_at != 0);
        println!("PASS API {} identical bodies and deleted origin", ch.kind)
    }
    s.rt.block_on(third.logout()).unwrap();
}
// A single loopback connection with no credentials. Only the exact synthetic
// post for this test may be committed. Drop the socket after the fixture's ACK.
fn lost_response(s: &mut controller::Controller, room: &str, tag: &str) {
    use std::io::{BufRead, Read};
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mock = Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let real = s.api.replace(mock).unwrap();
    let body = format!("{tag}-disconnect");
    *s.chat.drafts.text(room) = body.clone();
    s.send_to(room.to_string(), false);
    s.api = Some(real.clone());
    let key = s.chat.outbox[room].key.clone();
    listener.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let stream = loop {
        if let Ok((stream, _)) = listener.accept() {
            break stream;
        }
        assert!(start.elapsed() < Duration::from_secs(8));
        std::thread::sleep(Duration::from_millis(5))
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut input = std::io::BufReader::new(stream);
    let mut line = String::new();
    input.read_line(&mut line).unwrap();
    assert!(line.starts_with("POST /api/v4/posts "));
    let mut len = 0;
    loop {
        line.clear();
        assert!(input.read_line(&mut line).unwrap() > 0);
        if line.trim().is_empty() {
            break;
        }
        if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = size.trim().parse::<usize>().unwrap()
        }
    }
    assert!((1..4096).contains(&len));
    let mut raw = vec![0; len];
    input.read_exact(&mut raw).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(data["message"], body);
    assert_eq!(data["pending_post_id"], key);
    assert_eq!(data["channel_id"], room);
    let post = s.rt.block_on(real.send(room, &body, &key, "")).unwrap();
    assert_eq!(post.user_id, s.chat.me.id);
    drop(input);
}
fn main() -> eframe::Result {
    // Compile-check the desktop entry points without binding this fixture to the installed client.
    let _ = (ui::paste_hook, ui::protocol::launch);
    let out = PathBuf::from(std::env::var_os("FLOW_QA_OUT").unwrap());
    assert!(out.is_dir());
    tray_loop::run(
        "MatterFlow · local acceptance",
        eframe::NativeOptions {
            viewport: ViewportBuilder::default().with_inner_size([1180., 750.]),
            ..Default::default()
        },
        Box::new(move |cc| {
            let mut app = ui::App::new(&cc.egui_ctx, false);
            app.dock.welcome = true;
            if std::env::var_os("FLOW_TRAY_CHECK").is_some() {
                app.dock.welcome = false;
                app.upgrade.fixture();
                app.dock.cfg.strip = 1;
            }
            let q = Queue::default();
            cc.egui_ctx.add_plugin(Input(q.clone()));
            Ok(Box::new(Check {
                app,
                q,
                start: Instant::now(),
                at: Instant::now(),
                edited: String::new(),
                child: String::new(),
                phase: 0,
                round: 0,
                out,
                snap: None,
                peer: None,
                room: String::new(),
                root: String::new(),
                other: String::new(),
                tag: format!("route-{:08x}", rand::random::<u32>()),
            }))
        }),
    )
}
