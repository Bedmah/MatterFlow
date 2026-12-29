//! Windows interactive acceptance test. Fixed local origins only, no production vault.
#[path = "../src/controller.rs"]
mod controller;
#[path = "../assets/mark.rs"]
mod mark;
#[path = "../src/tray_loop.rs"]
mod tray_loop;
#[path = "../src/ui/mod.rs"]
mod ui;
use eframe::egui::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use ui::{
    express::{LAB, Phase},
    services::Page,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::core::{PCWSTR, w};
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};
// Send window messages only to the fixture window in this process.
fn pointer(h: *mut std::ffi::c_void, p: Pos2, dpi: f32, msg: u32) {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        assert_eq!(pid, std::process::id());
        let l = (p.x * dpi) as isize | (((p.y * dpi) as isize) << 16);
        assert_ne!(PostMessageW(h, msg, usize::from(msg != WM_LBUTTONUP), l), 0);
    }
}
// Capture the client pixels of the QA harness, including its composited WebView child.
fn capture(h: *mut std::ffi::c_void, name: &str) {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::*;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn PrintWindow(hwnd: HWND, dc: HDC, flags: u32) -> i32;
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        assert_eq!(pid, std::process::id());
        let mut r = RECT::default();
        assert_ne!(GetClientRect(h, &mut r), 0);
        let (w, hgt) = (r.right, r.bottom);
        let dc = GetDC(h);
        let mem = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, w, hgt);
        let old = SelectObject(mem, bmp);
        let ok = PrintWindow(h, mem, 3);
        SelectObject(mem, old);
        let mut info = BITMAPINFO::default();
        let hdr = &mut info.bmiHeader;
        hdr.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        hdr.biWidth = w;
        hdr.biHeight = -hgt;
        hdr.biPlanes = 1;
        hdr.biBitCount = 32;
        let mut data = vec![0u8; w as usize * hgt as usize * 4];
        let rows = GetDIBits(
            mem,
            bmp,
            0,
            hgt as u32,
            data.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(h, dc);
        if ok != 0 && rows == hgt {
            for px in data.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
                px[3] = 255;
            }
            let out = std::env::var("FLOW_QA_OUT").unwrap();
            image::save_buffer(
                format!("{out}/{name}.png"),
                &data,
                w as u32,
                hgt as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
}
type Record = Arc<Mutex<Vec<String>>>;
fn server() -> Record {
    let log = Record::default();
    let sink = log.clone();
    let socket = TcpListener::bind("127.0.0.1:18073").unwrap();
    std::thread::spawn(move || {
        for mut c in socket.incoming().flatten() {
            let dest = sink.clone();
            std::thread::spawn(move || {
                let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
                let mut buf = [0; 4096];
                let Ok(n) = c.read(&mut buf) else { return };
                let text = String::from_utf8_lossy(&buf[..n]);
                let url = text.split_whitespace().nth(1).unwrap_or("");
                if url.starts_with("/event/") || url == "/" || url == "/popup" || url == "/download"
                {
                    dest.lock().unwrap().push(url.to_owned());
                    println!("fixture {url}");
                }
                if url == "/offline" {
                    return;
                }
                let (body, mime) = match url {
                    "/popup" => (
                        "<title>Popup</title><script>window.opener&&fetch('/event/opener');setTimeout(()=>window.close(),1300)</script>",
                        "text/html",
                    ),
                    "/download" => (
                        "matterflow-webview-test",
                        "application/octet-stream\r\nContent-Disposition: attachment; filename=fixture.bin",
                    ),
                    "/" => (include_str!("fixture.html"), "text/html; charset=utf-8"),
                    _ => ("ok", "text/plain"),
                };
                let _ = write!(
                    c,
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nConnection: close\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    log
}
fn js(view: ICoreWebView2, source: &str) {
    // Only the test fixture implements these methods. Never run on a user profile.
    let script = format!("if(location.origin==='http://127.0.0.1:18073'){{{source}}}");
    let w: Vec<u16> = script.encode_utf16().chain([0]).collect();
    unsafe {
        view.ExecuteScript(
            PCWSTR(w.as_ptr()),
            &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
        )
        .unwrap()
    }
}
fn crash(v: &ICoreWebView2) {
    // Purpose-built regression for a renderer process failure on this disposable WebView.
    unsafe {
        v.CallDevToolsProtocolMethod(
            w!("Page.crash"),
            w!("{}"),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
        )
        .unwrap()
    }
}
struct Lab {
    app: ui::App,
    phase: usize,
    at: Instant,
    log: Record,
    hold: u64,
    loads: usize,
    revision: u64,
    tick: Instant,
    last: Phase,
    events: std::collections::VecDeque<Vec<Event>>,
    restored: bool,
    other: Page,
}
impl Lab {
    fn count(&self, name: &str) -> usize {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|x| *x == name)
            .count()
    }
    fn view(&self) -> ICoreWebView2 {
        self.app.dock.webs[&Page::Express].lab_view().unwrap()
    }
    fn phase(&mut self, n: usize) {
        self.phase = n;
        self.at = Instant::now();
        println!("step {n}");
    }
    fn switch(&mut self, ctx: &Context, page: Page) {
        self.app.dock.select(ctx, &mut self.app.state, page)
    }
    fn detach(&mut self, ctx: &Context, page: Page) {
        self.app.dock.detach(ctx, &mut self.app.state, page)
    }
    fn shot(&self, ctx: &Context, name: &str) {
        println!("SHOT {name}");
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::new(name.to_owned())));
    }
}
impl eframe::App for Lab {
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        if let Some(mut events) = self.events.pop_front() {
            input.events.append(&mut events);
            ctx.request_repaint();
        }
        if matches!(self.phase, 93..=95) {
            let p = ctx
                .data(|d| d.get_temp::<Rect>(Id::new("x_tab")))
                .unwrap()
                .center();
            let pos = if self.phase == 93 {
                p
            } else {
                p + vec2(4., 130.)
            };
            input.events.push(Event::PointerMoved(pos));
            if self.phase != 94 {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: self.phase == 93,
                    modifiers: Modifiers::NONE,
                });
            }
            self.phase += 1;
            ctx.request_repaint();
        }
    }
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        let step = self.phase;
        if (94..=95).contains(&step) {
            println!("frame {step} begin")
        }
        self.app.render_native(ctx, frame);
        if (94..=95).contains(&step) {
            println!("frame {step} end")
        }
        let win = match frame.window_handle().unwrap().as_raw() {
            RawWindowHandle::Win32(w) => w.hwnd.get() as *mut std::ffi::c_void,
            _ => panic!(),
        };
        let soak = std::env::var("FLOW_SOAK")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or_default();
        let hold = self.hold + if self.phase == 9 { soak } else { 0 };
        if self.tick.elapsed().as_secs() > self.hold * 10 + soak + 205 {
            panic!("timeout {}", self.phase)
        }
        let status = self.app.dock.webs[&Page::Express].phase;
        if self.last != status {
            println!("browser {status:?}");
            self.last = status;
        }
        let ms = self.at.elapsed().as_millis() as u64;
        let settling = matches!(
            self.phase,
            4 | 7 | 9 | 12 | 14 | 21 | 24 | 44 | 302 | 304 | 306 | 311 | 313
        );
        if ms > if settling { hold * 1000 + 24000 } else { 26000 } {
            panic!(
                "stalled {} {status:?} {:?}",
                self.phase, self.app.state.error
            )
        }
        let out = std::env::var("FLOW_QA_OUT").unwrap();
        ctx.input(|i| {
            for e in &i.events {
                if let Event::Screenshot {
                    image, user_data, ..
                } = e
                    && let Some(label) = user_data
                        .data
                        .as_ref()
                        .and_then(|v| v.downcast_ref::<String>())
                {
                    let bytes = image
                        .pixels
                        .iter()
                        .flat_map(|p| p.to_array())
                        .collect::<Vec<_>>();
                    image::save_buffer(
                        format!("{out}/{label}.png"),
                        &bytes,
                        image.width() as u32,
                        image.height() as u32,
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                }
            }
        });
        if ms < 300 {
            ctx.request_repaint_after(Duration::from_millis(75));
            return;
        }
        let ready = ms >= hold * 1000;
        if ready && settling && std::env::var_os("FLOW_MULTI").is_some() && self.hold >= 7 {
            let file = std::path::PathBuf::from(&out).join(format!("sample-{}", self.phase));
            if !file.is_file() {
                ctx.request_repaint_after(Duration::from_millis(250));
                return;
            }
        }
        if settling && !ready {
            ctx.request_repaint_after(Duration::from_millis(hold * 1000 - ms + 25));
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let empty_count = self.count("/event/empty");
        let denied = self.count("/event/denied");
        let granted = self.count("/event/granted");
        let restored = self.count("/event/restored");
        let active_notice = self.app.lab_notifications();
        let shown_count = self.count("/event/shown");
        let saved2 = self.count("/event/saved2");
        let restored2 = self.count("/event/restored2");
        let clicks = self.count("/event/clicked");
        let click = |events: &mut std::collections::VecDeque<Vec<Event>>, key: &str| {
            let pos = ctx
                .data(|d| d.get_temp::<Rect>(Id::new(key)))
                .unwrap_or_else(|| panic!("missing {key}"))
                .center();
            for pressed in [true, false] {
                events.push_back(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            events.push_back(vec![Event::PointerGone]);
        };
        if !self.events.is_empty() {
            return;
        }
        let second = self.other;
        let other = || self.app.dock.webs[&second].lab_view().unwrap();
        let s = &mut self.app.state;
        match self.phase {
            0 => {
                println!("QA hwnd {}", win as usize);
                if std::env::var_os("FLOW_UPGRADE").is_none() {
                    assert!(!self.app.dock.webs[&Page::Express].active());
                }
                assert!(s.isolated);
                if self.restored {
                    assert!(s.api.is_none());
                    s.paused = true;
                    self.app.dock.cfg.mm = false;
                    self.switch(ctx, Page::Express);
                    self.phase(40);
                    return;
                }
                s.form.address = "http://127.0.0.1:18065".into();
                s.probe();
                self.phase(1)
            }
            1 if !s.form.busy => {
                s.form.name = "flowanna".into();
                s.form.password = std::env::var("FLOW_TEST_PASSWORD").unwrap().into();
                s.form.remember = false;
                s.login();
                self.phase(2)
            }
            2 if s.chat.online
                && !s.chat.teams.is_empty()
                && !s.chat.listing
                && !s.chat.loading =>
            {
                let t = s
                    .chat
                    .teams
                    .iter()
                    .find(|t| t.name == "flowlab")
                    .unwrap()
                    .id
                    .clone();
                if s.chat.team != t {
                    s.team(t);
                    return;
                }
                if let Some(ch) = s.chat.channels.iter().find(|v| v.name == "design") {
                    s.open(ch.id.clone());
                    self.phase(3)
                }
            }
            3 if !s.chat.loading && !s.chat.feed.posts.is_empty() && ms > 1700 => {
                self.shot(ctx, "native");
                println!("MEASURE native");
                self.phase(4)
            }
            4 => {
                assert_eq!(self.count("/"), 0);
                self.switch(ctx, Page::Express);
                self.phase(5)
            }
            5 if status == Phase::Unavailable && std::env::var_os("FLOW_NO_RUNTIME").is_some() => {
                assert_eq!(self.count("/"), 0);
                assert!(self.app.state.chat.online);
                self.switch(ctx, Page::Mattermost);
                self.phase(51)
            }
            51 if ms > 1000 => {
                assert!(s.chat.online && !self.app.dock.webs[&Page::Express].active());
                println!("PASS unavailable runtime");
                s.logout(None);
                self.phase(52)
            }
            52 if !s.form.busy => ctx.send_viewport_cmd(ViewportCommand::Close),
            5 if status == Phase::Unknown && ms > 1100 && (empty_count > 0 || ms > 8500) => {
                assert_eq!(self.count("/event/empty"), 1);
                self.app.dock.cfg.accounts[0].background = false;
                self.switch(ctx, Page::Mattermost);
                self.phase(6)
            }
            6 if ms > 1400 => {
                assert!(!self.app.dock.webs[&Page::Express].active());
                println!("MEASURE abandoned");
                self.app.dock.cfg.accounts[0].background = true;
                self.phase(7)
            }
            7 => {
                self.switch(ctx, Page::Express);
                self.phase(8)
            }
            8 if status == Phase::Unknown && ms > 1250 => {
                if self.count("/event/saved") == 0 {
                    let v = self.view();
                    js(v, "permissions()");
                    self.phase(81);
                }
            }
            81 if self.app.dock.webs[&Page::Express].permission() == Some(0) => {
                self.shot(ctx, "consent");
                self.phase(82)
            }
            82 => {
                self.app
                    .dock
                    .webs
                    .get_mut(&Page::Express)
                    .unwrap()
                    .answer(Some(false));
                self.phase(83)
            }
            83 if denied > 0 => {
                self.app
                    .dock
                    .webs
                    .get_mut(&Page::Express)
                    .unwrap()
                    .change_permission(0, None);
                self.phase(84)
            }
            84 if self.app.dock.webs[&Page::Express].decisions[0].is_none() => {
                js(self.view(), "permissions()");
                self.phase(85)
            }
            85 if self.app.dock.webs[&Page::Express].permission() == Some(0) => {
                self.app
                    .dock
                    .webs
                    .get_mut(&Page::Express)
                    .unwrap()
                    .answer(Some(true));
                self.phase(86)
            }
            86 if granted > 0 => {
                println!("PASS deny, reset and allow");
                js(self.view(), "create()");
                self.phase(8)
            }
            8 if status == Phase::Ready
                && self.app.dock.webs[&Page::Express].unread == Some(7)
                && ms > 2400 =>
            {
                assert!(self.app.dock.webs[&Page::Express].hosted_notifications);
                self.loads = self.count("/");
                capture(win, "web");
                println!("MEASURE both");
                self.phase(9)
            }
            9 if std::env::var_os("FLOW_MULTI").is_some() => {
                let d = &mut self.app.dock;
                d.cfg.accounts[0].name = "eXpress Work".into();
                self.switch(ctx, Page::Settings);
                self.phase(330)
            }
            330 => {
                click(&mut self.events, "qa_add_service");
                self.phase(329)
            }
            329 => {
                click(&mut self.events, "qa_create_web");
                self.phase(331)
            }
            331 => {
                click(&mut self.events, "qa_instance_name");
                let key = |key, pressed| Event::Key {
                    key, physical_key: None, pressed, repeat: false,
                    modifiers: Modifiers::CTRL | Modifiers::COMMAND,
                };
                self.events.push_back(vec![key(Key::A, true), key(Key::A, false)]);
                self.events
                    .push_back(vec![Event::Text("eXpress Office".into())]);
                self.phase(332)
            }
            332 if ms > 700 => {
                self.shot(ctx, "form");
                click(&mut self.events, "qa_save_instance");
                self.phase(333)
            }
            333 if self.app.dock.cfg.accounts.len() == 2 => {
                let a = &self.app.dock.cfg.accounts[1];
                assert_eq!(a.name, "eXpress Office");
                assert_eq!(a.url, LAB);
                self.other = a.id;
                self.phase(300)
            }
            300 if self.app.dock.webs[&second].phase == Phase::Unknown
                && ms > 1050
                && (empty_count >= 3 || ms > 6000) =>
            {
                assert_eq!(self.count("/event/empty"), 3);
                assert_eq!(self.app.dock.webs[&Page::Express].site_visible, Some(false));
                assert_eq!(self.app.dock.webs[&second].decisions[0], None);
                assert_eq!(self.app.dock.webs[&Page::Express].decisions[0], Some(true));
                js(other(), "independent();permissions()");
                self.phase(301)
            }
            301 if self.app.dock.webs[&second].permission() == Some(0) && saved2 == 1 => {
                self.app
                    .dock
                    .webs
                    .get_mut(&second)
                    .unwrap()
                    .answer(Some(true));
                self.phase(320)
            }
            320 if granted >= 2 && ms >= 900 => {
                assert!(
                    self.app.dock.webs[&Page::Express].signed
                        && !self.app.dock.webs[&second].signed
                );
                self.switch(ctx, Page::Mattermost);
                println!("MEASURE twoProfiles");
                self.phase(302)
            }
            302 => {
                assert!(s.chat.online);
                for w in self.app.dock.webs.values() {
                    assert!(w.active());
                    assert_eq!(w.site_visible, Some(false))
                }
                js(other(), "alertSite()");
                js(self.view(), "alertSite()");
                self.phase(321)
            }
            321 if active_notice == (Some(true), 1) => {
                for w in self.app.dock.webs.values() {
                    assert!(w.received >= 1 && w.queued >= 1)
                }
                unsafe {
                    PostMessageW(
                        win,
                        WM_APP + 47,
                        self.app.lab_token(),
                        NIN_BALLOONUSERCLICK as isize,
                    );
                }
                self.phase(322)
            }
            322 if clicks == 1 && active_notice == (Some(true), 0) => {
                let d = &self.app.dock;
                assert_eq!(d.webs[&d.page].clicked, 1);
                unsafe {
                    PostMessageW(
                        win,
                        WM_APP + 47,
                        self.app.lab_token(),
                        NIN_BALLOONUSERCLICK as isize,
                    );
                }
                self.phase(323)
            }
            323 if clicks == 2 => {
                for w in self.app.dock.webs.values() {
                    assert_eq!(w.clicked, 1)
                }
                println!(
                    "PASS simultaneous same tag, notifications without login, routed callbacks"
                );
                self.switch(ctx, Page::Mattermost);
                self.detach(ctx, Page::Express);
                self.detach(ctx, second);
                self.phase(303);
            }
            303 if ms > 1000 => {
                let d = &self.app.dock;
                assert!(s.chat.online && d.detached.len() == 2 && d.page == Page::Mattermost);
                let h1 = d.webs[&Page::Express].host().unwrap();
                let h2 = d.webs[&second].host().unwrap();
                assert_ne!(h1, h2);
                capture(h1, "work");
                capture(h2, "office");
                println!("MEASURE threeWindows");
                self.phase(304)
            }
            304 => {
                self.detach(ctx, second);
                self.detach(ctx, Page::Express);
                self.switch(ctx, Page::Mattermost);
                self.phase(305)
            }
            305 if ms > 900 => {
                assert_eq!(self.count("/"), 3);
                for w in self.app.dock.webs.values() {
                    assert_eq!(w.site_visible, Some(false), "merged web still visible")
                }
                self.shot(ctx, "three-tabs");
                self.phase(if std::env::var_os("FLOW_CYCLES").is_some() {
                    400
                } else {
                    324
                })
            }
            n @ 400..=499 if ms >= 135 => {
                self.switch(
                    ctx,
                    [second, Page::Express, Page::Mattermost][(n - 400) % 3],
                );
                self.phase(n + 1)
            }
            n @ 500..=539 if ms >= 255 => {
                self.detach(ctx, Page::Express);
                self.phase(n + 1)
            }
            540 if ms > 850 => {
                self.switch(ctx, Page::Mattermost);
                assert_eq!(self.count("/"), 3);
                assert!(self.app.dock.detached.is_empty());
                println!("PASS 100 switches, 20 detach cycles");
                self.phase(324)
            }
            324 if ms > 800 => {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                println!("MEASURE backgroundAll");
                self.phase(306)
            }
            306 => {
                assert!(
                    s.chat.online && self.app.dock.webs.values().all(|w| w.active() && !w.shown)
                );
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                unsafe {
                    ShowWindow(win, SW_RESTORE);
                }
                self.switch(ctx, second);
                self.switch(ctx, Page::Settings);
                self.phase(307)
            }
            307 if ms > 1000 => {
                self.shot(ctx, "accounts");
                self.phase(325)
            }
            325 if ms > 750 => {
                let key = |key, pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::CTRL | Modifiers::COMMAND,
                };
                click(&mut self.events, "qa_instance_name");
                self.events
                    .push_back(vec![key(Key::A, true), key(Key::A, false)]);
                self.events.push_back(vec![Event::Text("Office QA".into())]);
                click(&mut self.events, "qa_save_instance");
                self.phase(334)
            }
            334 if ms > 700 => {
                assert_eq!(self.app.dock.cfg.accounts[1].name, "Office QA");
                click(&mut self.events, "qa_diag");
                self.phase(337)
            }
            337 if ms > 600 => {
                let pos = ctx
                    .data(|d| d.get_temp::<Rect>(Id::new("qa_instance_name")))
                    .unwrap()
                    .center();
                self.events.push_back(vec![Event::PointerMoved(pos)]);
                self.events.push_back(vec![
                    Event::PointerMoved(pos),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0., -530.),
                        modifiers: Modifiers::NONE,
                    },
                ]);
                self.phase(335)
            }
            335 if ms > 800 => {
                self.shot(ctx, "diagnostics");
                for w in self.app.dock.webs.values() {
                    assert_eq!(w.site_visible, Some(false), "restored web still visible")
                }
                self.phase(336)
            }
            336 if ms > 800 => {
                self.app.dock.cfg.accounts[1].zoom = 120;
                assert_eq!(self.count("/"), 3);
                let cfg = serde_json::to_vec(&self.app.dock.cfg).unwrap();
                let old = self.app.dock.webs[&Page::Express].root.clone();
                let mut new =
                    ui::services::Services::new(serde_json::from_slice(&cfg).unwrap(), true);
                for w in new.webs.values_mut() {
                    w.root = old.clone();
                }
                self.app.dock = new;
                self.phase(308)
            }
            308 if restored > 0 && restored2 == 1 && ms > 1800 => {
                let d = &self.app.dock;
                assert!(
                    d.webs[&Page::Express].signed
                        && d.webs[&second].active()
                        && !d.webs[&second].signed
                );
                assert_eq!(d.name(second), "Office QA");
                assert_eq!(d.webs[&second].zoom, 120);
                assert_eq!(d.webs[&Page::Express].zoom, 100);
                for w in d.webs.values() {
                    assert_eq!(w.decisions[0], Some(true))
                }
                println!("PASS independent sessions and permissions restored at same URL");
                crash(&other());
                self.phase(309)
            }
            309 if restored2 == 2 && ms > 1300 => {
                assert_eq!(restored, 1);
                assert!(s.chat.online);
                self.app
                    .dock
                    .webs
                    .get_mut(&second)
                    .unwrap()
                    .change_permission(0, Some(false));
                self.phase(310)
            }
            310 if self.app.dock.webs[&second].decisions[0] == Some(false) => {
                assert_eq!(self.app.dock.webs[&Page::Express].decisions[0], Some(true));
                self.app.dock.disable(second);
                println!("MEASURE oneDisabled");
                self.phase(311)
            }
            311 => {
                assert!(
                    s.chat.online
                        && !self.app.dock.webs[&second].active()
                        && self.app.dock.webs[&Page::Express].active()
                );
                self.app.dock.disable(Page::Express);
                println!("MEASURE bothDisabled");
                self.phase(313)
            }
            313 => {
                assert!(s.chat.online && self.app.dock.webs.values().all(|w| !w.active()));
                println!("PASS multi");
                s.logout(None);
                self.phase(29)
            }
            9 => {
                println!("normal {}", self.app.dock.webs[&Page::Express].stats());
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
                self.phase(91)
            }
            91 if ms > 1000 => {
                capture(win, "max");
                println!("max {}", self.app.dock.webs[&Page::Express].stats());
                ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
                self.app.dock.cfg.accounts[0].zoom = 120;
                self.phase(92)
            }
            92 if ms > 950 => {
                println!("restored {}", self.app.dock.webs[&Page::Express].stats());
                self.app.dock.cfg.accounts[0].zoom = 100;
                self.phase(93)
            }
            96 => {
                println!(
                    "drag result {:?}",
                    self.app.dock.detached.iter().copied().next()
                );
                assert_eq!(
                    self.app.dock.detached.iter().copied().next(),
                    Some(Page::Express)
                );
                self.phase(10)
            }
            10 if ms > 1100 => {
                assert_eq!(self.count("/"), self.loads);
                println!("detached {}", self.app.dock.webs[&Page::Express].stats());
                let h = self.app.dock.webs[&Page::Express].host().unwrap();
                capture(h, "detached");
                js(
                    self.view(),
                    "let probe=document.createElement('input');document.body.appendChild(probe);probe.focus();probe.addEventListener('input',()=>report('typed'));if(document.hasFocus())report('focus');",
                );
                unsafe {
                    assert_ne!(
                        SetWindowPos(
                            h,
                            std::ptr::null_mut(),
                            110,
                            80,
                            900,
                            620,
                            SWP_NOZORDER | SWP_NOACTIVATE
                        ),
                        0
                    );
                }
                self.phase(101)
            }
            101 if ms > 900 => {
                println!(
                    "resize {} · focus={}",
                    self.app.dock.webs[&Page::Express].stats(),
                    self.count("/event/focus")
                );
                unsafe {
                    self.view()
                        .CallDevToolsProtocolMethod(
                            w!("Input.insertText"),
                            w!(r#"{"text":"Ж"}"#),
                            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                                |_, _| Ok(()),
                            )),
                        )
                        .unwrap();
                }
                assert_eq!(self.count("/"), self.loads);
                println!("MEASURE windows");
                self.phase(12)
            }
            12 => {
                println!("WebView char events {}", self.count("/event/typed"));
                self.detach(ctx, Page::Express);
                self.app.lab_quiet(true);
                js(
                    self.view(),
                    "alertSite(); if(navigator.mediaDevices && navigator.mediaDevices.getUserMedia && navigator.mediaDevices.getDisplayMedia && navigator.clipboard && window.RTCPeerConnection)report('mediaAPI')",
                );
                self.phase(120)
            }
            120 if ms > 1450 && ui::express::lab_received() > 0 => {
                assert_eq!(self.app.lab_notifications(), (None, 0));
                assert_eq!(self.count("/event/shown"), 0);
                assert_eq!(ui::express::lab_received(), 1);
                println!(
                    "PASS DND, media APIs available {}",
                    self.count("/event/mediaAPI") == 1
                );
                self.app.lab_quiet(false);
                let s = &mut self.app.state;
                let recipient = s.chat.me.id.clone();
                s.rt.spawn(async move {
                    let (other, user) = matterflow::api::Api::new("http://127.0.0.1:18065")
                        .unwrap()
                        .login(
                            "flowivan",
                            &std::env::var("FLOW_TEST_PASSWORD").unwrap(),
                            "",
                        )
                        .await
                        .unwrap();
                    let channel = other.direct(&user.id, &recipient).await.unwrap().id;
                    let sent = other
                        .send(
                            &channel,
                            "Проверка уведомлений в фоне",
                            &format!("{}:{}", user.id, rand::random::<u64>()),
                            "",
                        )
                        .await;
                    other.logout().await.unwrap();
                    sent.unwrap();
                });
                self.phase(121)
            }
            121 if active_notice == (Some(false), 0) => {
                assert_eq!(self.app.dock.page, Page::Express);
                unsafe {
                    PostMessageW(
                        win,
                        WM_APP + 47,
                        self.app.lab_token(),
                        NIN_BALLOONUSERCLICK as isize,
                    );
                }
                self.phase(122)
            }
            122 if self.app.dock.page == Page::Mattermost
                && s.chat.active().is_some_and(|c| c.kind == "D")
                && !s.running("jump") =>
            {
                assert!(
                    s.chat
                        .feed
                        .posts
                        .iter()
                        .any(|p| p.message == "Проверка уведомлений в фоне")
                );
                println!("PASS background Mattermost click");
                self.switch(ctx, Page::Express);
                self.phase(13)
            }
            13 if ms > 800 => {
                assert_eq!(self.count("/"), self.loads);
                self.app.dock.cfg.mm_background = false;
                println!("MEASURE web");
                self.phase(14)
            }
            14 => {
                assert!(self.app.state.paused);
                self.app.dock.cfg.mm_background = true;
                self.switch(ctx, Page::Mattermost);
                self.phase(15)
            }
            15 if ms > 1600 => {
                assert!(self.app.state.chat.online);
                js(self.view(), "alertSite();alertSite()");
                self.phase(16)
            }
            16 if ms > 950 => {
                assert_eq!(self.app.dock.webs[&Page::Express].unread, Some(7));
                assert!(self.app.dock.webs[&Page::Express].activity);
                assert_eq!(active_notice, (Some(true), 0));
                unsafe {
                    PostMessageW(
                        win,
                        WM_APP + 47,
                        self.app.lab_token(),
                        NIN_BALLOONSHOW as isize,
                    );
                }
                self.phase(17)
            }
            17 if ms > 560 => {
                unsafe {
                    PostMessageW(
                        win,
                        WM_APP + 47,
                        self.app.lab_token(),
                        NIN_BALLOONUSERCLICK as isize,
                    );
                }
                self.phase(18)
            }
            18 if ms > 1300 => {
                assert_eq!(self.app.dock.page, Page::Express);
                assert_eq!(self.count("/event/clicked"), 1);
                assert!(self.count("/event/shown") > 0);
                assert_eq!(self.count("/event/shown"), 1);
                assert_eq!(ui::express::lab_received(), 3);
                println!("PASS web click, coalesced tag");
                js(self.view(), "alertSite()");
                self.phase(180)
            }
            180 if active_notice == (Some(true), 0) => {
                unsafe {
                    PostMessageW(
                        win,
                        WM_APP + 47,
                        self.app.lab_token(),
                        NIN_BALLOONSHOW as isize,
                    );
                }
                self.phase(181)
            }
            181 if shown_count == 2 => {
                unsafe {
                    PostMessageW(
                        win,
                        WM_APP + 47,
                        self.app.lab_token(),
                        NIN_BALLOONTIMEOUT as isize,
                    );
                }
                self.phase(182)
            }
            182 if ms > 1000 => {
                assert_eq!(ui::express::lab_closed(), 1);
                assert_eq!(active_notice, (None, 0));
                assert_eq!(self.count("/event/clicked"), 1);
                println!("PASS shown then dismissed");
                js(self.view(), "popup()");
                self.phase(19)
            }
            19 if ms > 2600 => {
                assert_eq!(self.count("/event/opener"), 1);
                assert_eq!(self.app.dock.webs[&Page::Express].windows(), 1);
                js(self.view(), "download()");
                self.phase(20)
            }
            20 if ms > 1100
                && (self.app.dock.webs[&Page::Express]
                    .root
                    .join("fixture-download.bin")
                    .is_file()
                    || ms > 18000) =>
            {
                assert_eq!(
                    std::fs::read(
                        self.app.dock.webs[&Page::Express]
                            .root
                            .join("fixture-download.bin")
                    )
                    .unwrap(),
                    b"matterflow-webview-test"
                );
                self.switch(ctx, Page::Settings);
                self.phase(201)
            }
            201 if ms > 700 => {
                self.shot(ctx, "services");
                self.phase(202)
            }
            202 if ms > 500 => {
                self.switch(ctx, Page::Mattermost);
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                println!("MEASURE background");
                self.phase(21)
            }
            21 => {
                assert!(s.chat.online && self.app.dock.webs[&Page::Express].signed);
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                self.detach(ctx, Page::Mattermost);
                self.phase(22)
            }
            22 if ms > 1800 => {
                assert_eq!(
                    self.app.dock.detached.iter().copied().next(),
                    Some(Page::Mattermost)
                );
                let h = ui::express::test_mm().expect("detached Mattermost");
                let p = ctx
                    .data(|d| d.get_temp::<Rect>(Id::new("qa_composer")))
                    .expect("editor")
                    .center();
                unsafe {
                    SetWindowPos(
                        h,
                        std::ptr::null_mut(),
                        145,
                        75,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                pointer(h, p, ctx.pixels_per_point(), WM_MOUSEMOVE);
                pointer(h, p, ctx.pixels_per_point(), WM_LBUTTONDOWN);
                self.phase(221)
            }
            221 => {
                let h = ui::express::test_mm().unwrap();
                let p = ctx
                    .data(|d| d.get_temp::<Rect>(Id::new("qa_composer")))
                    .unwrap()
                    .center();
                pointer(h, p, ctx.pixels_per_point(), WM_LBUTTONUP);
                self.phase(222)
            }
            222 => {
                let h = ui::express::test_mm().unwrap();
                unsafe {
                    PostMessageW(h, WM_KEYDOWN, 65, 0x001e0001);
                    PostMessageW(h, WM_CHAR, 'Ж' as usize, 0x001e0001);
                    PostMessageW(h, WM_KEYUP, 65, 0xc01e0001);
                }
                self.phase(223)
            }
            223 => {
                capture(ui::express::test_mm().unwrap(), "native-window");
                println!(
                    "MM input {}",
                    !s.chat.drafts.get(&s.chat.current).is_empty()
                );
                self.detach(ctx, Page::Mattermost);
                self.phase(23)
            }
            23 if ms > 600 => {
                self.app.dock.disable(Page::Express);
                println!("MEASURE disabled");
                self.phase(24)
            }
            24 => {
                self.switch(ctx, Page::Express);
                self.phase(25)
            }
            25 if status == Phase::Ready && restored > 0 && ms > 1200 => {
                js(self.view(), "location.href='/offline'");
                self.phase(251)
            }
            251 if status == Phase::Offline => {
                assert!(self.app.dock.webs[&Page::Express].signed && self.app.state.chat.online);
                unsafe { self.view().Navigate(w!("http://127.0.0.1:18073/")).unwrap() }
                self.phase(252)
            }
            252 if status == Phase::Ready && restored > 1 && ms > 1050 => {
                self.revision = self.app.dock.webs[&Page::Express].revision;
                crash(&self.view());
                self.phase(26)
            }
            26 if status == Phase::Ready
                && self.app.dock.webs[&Page::Express].revision > self.revision
                && ms > 2000 =>
            {
                assert!(s.chat.online);
                js(self.view(), "expire()");
                self.phase(27)
            }
            27 if status == Phase::Expired => {
                self.switch(ctx, Page::Mattermost);
                self.phase(28)
            }
            28 if ms > 1200 => {
                assert!(!self.app.dock.webs[&Page::Express].active());
                s.logout(None);
                self.phase(29)
            }
            29 if !s.form.busy => {
                assert!(s.api.is_none());
                println!("PASS dual");
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
            40 if status == Phase::Ready && self.count("/event/restored") == 1 && ms > 1800 => {
                println!("PASS restart");
                println!("MEASURE webOnly");
                self.phase(44)
            }
            44 => {
                js(self.view(), "logout()");
                self.phase(41)
            }
            41 if status == Phase::Expired => {
                self.app.dock.disable(Page::Express);
                self.app
                    .dock
                    .webs
                    .get_mut(&Page::Express)
                    .unwrap()
                    .start(ctx, LAB, "", true, false);
                self.phase(42)
            }
            42 if status == Phase::Cleared => {
                self.switch(ctx, Page::Express);
                self.phase(43)
            }
            43 if status == Phase::Unknown && self.count("/event/empty") == 1 => {
                self.app.dock.disable(Page::Express);
                println!("PASS cleared");
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
            _ => {}
        }
    }
}
fn main() -> eframe::Result {
    // Compile-check the desktop entry points without binding this fixture to the installed client.
    let _ = (ui::paste_hook, ui::protocol::launch);
    let log = server();
    let opts = eframe::NativeOptions {
        centered: true,
        viewport: ViewportBuilder::default().with_inner_size([1180., 750.]),
        ..Default::default()
    };
    tray_loop::run(
        "MatterFlow · Windows QA",
        opts,
        Box::new(move |cc| {
            let mut app = ui::App::new(&cc.egui_ctx, false);
            let tag = std::env::var("FLOW_TEST_TAG").unwrap();
            assert!(tag.chars().all(|c| c.is_ascii_alphanumeric()) && !tag.is_empty());
            if std::env::var_os("FLOW_UPGRADE").is_some() {
                assert_eq!(tag, "upgrade8");
                let mut old: ui::services::Prefs = serde_json::from_str(
                    r#"{"x":true,"x_auto":true,"x_background":true,"tab":"Express","mm":false}"#,
                )
                .unwrap();
                old.zoom = 110;
                app.dock = ui::services::Services::new(old, true);
                app.dock.webs.get_mut(&Page::Express).unwrap().root =
                    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
                        .join("MatterFlowLab/legacy/test-web");
            }
            app.dock
                .webs
                .get_mut(&Page::Express)
                .unwrap()
                .root
                .push(tag);
            Ok(Box::new(Lab {
                app,
                events: Default::default(),
                phase: 0,
                other: Page::Settings,
                log,
                at: Instant::now(),
                tick: Instant::now(),
                hold: std::env::var("FLOW_HOLD")
                    .ok()
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(3),
                loads: 0,
                revision: 0,
                last: Phase::Off,
                restored: std::env::var_os("FLOW_RESTORE").is_some(),
            }))
        }),
    )
}
