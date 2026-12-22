//! Synthetic, loopback-only process tree and interaction benchmark.
#[path = "../src/controller.rs"]
mod controller;
#[path = "../assets/mark.rs"]
mod mark;
#[path = "../src/ui/mod.rs"]
mod ui;
use eframe::egui::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::{Graphics::Dwm::*, UI::WindowsAndMessaging::*};
fn compositor() -> [u64; 5] {
    let mut x = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    let hr = unsafe { DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut x) };
    if hr != 0 {
        println!("DWM not available ({hr})");
        return [0; 5];
    }
    [
        x.cRefresh,
        x.cFrame,
        x.cFramesDisplayed,
        x.cFramesDropped,
        x.cFramesMissed,
    ]
}
fn stats(label: &str, times: &mut [u128]) {
    times.sort_unstable();
    println!(
        "{label} n={} p50={} p95={} p99={} max={} us",
        times.len(),
        times[times.len() / 2],
        times[(times.len() * 95 - 1) / 100],
        times[(times.len() * 99 - 1) / 100],
        times[times.len() - 1]
    );
}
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
fn history(c: &mut controller::Chat) {
    if c.feed.posts.len() > 500 {
        return;
    }
    let start = c.feed.posts.first().unwrap().create_at;
    let other = c
        .feed
        .posts
        .iter()
        .find(|p| p.user_id != c.me.id)
        .unwrap()
        .user_id
        .clone();
    for i in 0..1100 {
        let text = match i % 15 {
            0 => "Стенд готов. **Проверка сборки** ✅".to_owned(),
            1 => "Собрал пример с частичным обновлением списка.".to_owned(),
            2 => "\x60\x60\x60rust\nlet value = 2;\nassert_eq!(value * 3, 6);\n\x60\x60\x60"
                .to_owned(),
            3 => format!("https://example.invalid/{}", "data".repeat(89)),
            4 => "Проект\n\n|Режим|Состояние|\n|---|---|\n|Превью|Готово|".to_owned(),
            5 => "> Заметка по встрече\n\nОставлю комментарий в треде".to_owned(),
            _ => format!(
                "Пункт {i} · {}",
                "Обновление данных. ".repeat((i % 8 + 1) as usize)
            ),
        };
        c.feed.upsert(matterflow::model::Post {
            id: format!("local-{i:04}"),
            user_id: if i % 6 < 3 {
                other.clone()
            } else {
                c.me.id.clone()
            },
            kind: if i % 15 == 13 {
                "system_join_channel".into()
            } else {
                String::new()
            },
            channel_id: c.current.clone(),
            create_at: start - (1100 - i) * 30000,
            message: text,
            ..Default::default()
        });
    }
}
struct Benchmark {
    app: ui::App,
    start: Instant,
    at: Instant,
    stage: u8,
    frames: Vec<u128>,
    switch: Option<Instant>,
    duration: u64,
    idle_frames: u64,
    dwm: [u64; 5],
    previous: Instant,
    input: Instant,
    gaps: Vec<u128>,
    input_times: Vec<u128>,
    long: bool,
    steps: usize,
}
impl eframe::App for Benchmark {
    fn update(&mut self, ctx: &Context, win: &mut eframe::Frame) {
        let frame = Instant::now();
        self.app.render(ctx);
        if self.stage == 5 {
            self.frames.push(frame.elapsed().as_micros())
        }
        let s = &mut self.app.state;
        if self.start.elapsed().as_secs() > self.duration + 360 {
            panic!("timeout {}", self.stage)
        }
        assert!(s.error.is_none(), "stage {}: {:?}", self.stage, s.error);
        let ms = self.at.elapsed().as_millis();
        let mut advance = true;
        match self.stage {
            0 => {
                println!("first frame {} ms", self.start.elapsed().as_millis());
                s.form.address = "http://127.0.0.1:18065".into();
                s.probe()
            }
            1 if !s.form.busy => {
                s.form.remember = false;
                s.form.name = "flowanna".into();
                s.form.password = std::env::var("FLOW_TEST_PASSWORD").unwrap().into();
                s.login()
            }
            2 if s.chat.online
                && !s.chat.teams.is_empty()
                && !s.chat.listing
                && !s.chat.loading =>
            {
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
                    advance = false
                } else if let Some(ch) = s.chat.channels.iter().find(|v| v.name == "design") {
                    s.open(ch.id.clone())
                } else {
                    advance = false
                }
            }
            3 if !s.chat.loading && !s.chat.feed.posts.is_empty() && ms > 2500 => {
                println!("IDLE {} ms", self.start.elapsed().as_millis());
                ctx.request_repaint_after(Duration::from_secs(self.duration));
            }
            4 if ms >= u128::from(self.duration) * 1000 => {
                println!("after idle · {} frames", self.idle_frames);
                let dm = s
                    .chat
                    .channels
                    .iter()
                    .find(|ch| ch.kind == "D")
                    .unwrap()
                    .id
                    .clone();
                s.open(dm)
            }
            4 => {
                self.idle_frames += 1;
                if matches!(self.idle_frames, 20 | 100 | 200 | 410) {
                    println!(
                        "wake {} {:?} focused={}",
                        self.idle_frames,
                        ctx.repaint_causes(),
                        ctx.input(|i| i.focused)
                    );
                }
                ctx.request_repaint_after(
                    Duration::from_secs(self.duration).saturating_sub(self.at.elapsed()),
                );
                return;
            }
            5 if !s.chat.loading && !s.chat.feed.posts.is_empty() && ms > 270 => {
                let ch = s
                    .chat
                    .channels
                    .iter()
                    .find(|c| c.name == "design")
                    .unwrap()
                    .id
                    .clone();
                self.switch = Some(Instant::now());
                s.open(ch);
                assert!(!s.chat.feed.posts.is_empty());
                self.frames.clear();
            }
            6 => {
                println!(
                    "cached switch including next frame {} us",
                    self.switch.unwrap().elapsed().as_micros()
                );
                self.frames.clear();
                self.dwm = compositor();
                self.previous = frame;
            }
            7 => {
                self.gaps
                    .push(frame.duration_since(self.previous).as_micros());
                self.previous = frame;
                self.input_times.push(self.input.elapsed().as_micros());
                self.frames.push(frame.elapsed().as_micros());
                if self.frames.len() < 120 {
                    ctx.request_repaint();
                    return;
                }
                self.frames.sort_unstable();
                println!(
                    "frames 120 in {} ms, render median {} us, p95 {} us",
                    ms, self.frames[60], self.frames[113]
                );
                stats("layout", &mut self.frames);
                stats("loop", &mut self.gaps);
                stats("raw-to-ui", &mut self.input_times);
                let mut d = compositor();
                for (x, y) in d.iter_mut().zip(self.dwm) {
                    *x = x.saturating_sub(y);
                }
                println!("desktop DWM refresh/compose/shown/dropped/missed {d:?}");
                if self.long {
                    self.frames.clear();
                    self.gaps.clear();
                    self.input_times.clear();
                    s.chat.go_end = true;
                } else {
                    self.stage += 1;
                    s.logout(None)
                }
            }
            8 if self.long => {
                let i = self.steps;
                if (8..40).contains(&i)
                    || (90..106).contains(&i)
                    || [
                        170, 215, 335, 515, 682, 863, 1020, 1180, 1520, 1700, 2010, 2300, 2490,
                    ]
                    .contains(&i)
                {
                    let RawWindowHandle::Win32(w) = win.window_handle().unwrap().as_raw() else {
                        panic!()
                    };
                    unsafe {
                        assert_eq!(DwmFlush(), 0);
                    }
                    capture(w.hwnd.get() as *mut _, &format!("frame-{i:04}"));
                }
                if i == 48 {
                    history(&mut s.chat);
                    println!("stress {} posts", s.chat.feed.posts.len());
                }
                if i == 49 || i == 150 || i == 1300 || i == 2450 {
                    println!("sample {i}");
                    self.previous = frame;
                    self.dwm = compositor();
                }
                if (151..1300).contains(&i) || (1301..2450).contains(&i) {
                    self.gaps
                        .push(frame.duration_since(self.previous).as_micros());
                    self.previous = frame;
                    self.frames.push(frame.elapsed().as_micros());
                    self.input_times.push(self.input.elapsed().as_micros());
                }
                if i == 1299 || i == 2449 {
                    stats("motion-layout", &mut self.frames);
                    stats("motion-loop", &mut self.gaps);
                    stats("motion-input", &mut self.input_times);
                    self.frames.clear();
                    self.gaps.clear();
                    self.input_times.clear();
                    let mut d = compositor();
                    for (x, y) in d.iter_mut().zip(self.dwm) {
                        *x = x.saturating_sub(y)
                    }
                    println!("motion desktop DWM refresh/compose/shown/dropped/missed {d:?}");
                }
                if (1300..2450).contains(&i) && i.is_multiple_of(95) {
                    self.app.light = !self.app.light;
                    self.app.dock.cfg.classic = (i / 95).is_multiple_of(3);
                    self.app.dock.cfg.text_size = 13 + ((i / 95) % 8) as u8;
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                        780. + ((i / 95) % 6) as f32 * 96.,
                        672.,
                    )));
                }
                if i == 1390 || i == 1810 {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(true))
                }
                if i == 1500 || i == 1950 {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(false))
                }
                if i > 2450 && i < 3070 && i.is_multiple_of(60) && !s.chat.loading {
                    let design = s.chat.active().is_some_and(|c| c.name == "design");
                    if let Some(ch) = s.chat.channels.iter().find(|c| {
                        if design {
                            c.kind == "D"
                        } else {
                            c.name == "design"
                        }
                    }) {
                        s.open(ch.id.clone());
                        println!("switched");
                    }
                }
                // Extra QA-only synchronization probe, separate from the unmodified VSync run.
                if (3070..=3190).contains(&i) {
                    assert_eq!(unsafe { DwmFlush() }, 0);
                    if i == 3070 {
                        self.dwm = compositor();
                        self.previous = Instant::now();
                        self.gaps.clear();
                    } else {
                        self.gaps.push(self.previous.elapsed().as_micros());
                        self.previous = Instant::now();
                    }
                    if i == 3190 {
                        stats("DwmFlush-to-DwmFlush", &mut self.gaps);
                        let mut d = compositor();
                        for (x, y) in d.iter_mut().zip(self.dwm) {
                            *x = x.saturating_sub(y)
                        }
                        println!("flush desktop DWM refresh/compose/shown/dropped/missed {d:?}");
                    }
                }
                if i < 3190 {
                    self.steps += 1;
                    ctx.request_repaint();
                    return;
                }
                s.logout(None)
            }
            9 if !s.form.busy => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            _ => advance = false,
        }
        if advance {
            self.stage += 1;
            self.at = Instant::now()
        }
        if self.stage != 4 {
            ctx.request_repaint_after(Duration::from_millis(12))
        }
    }
    fn raw_input_hook(&mut self, _ctx: &Context, input: &mut RawInput) {
        self.input = Instant::now();
        if self.stage == 8 && self.long {
            let i = self.steps;
            let pos = if i < 48 {
                pos2(618., if i.is_multiple_of(2) { 357. } else { 489. })
            } else if i < 1300 {
                pos2(460. + (i * 137 % 510) as f32, 156. + (i * 173 % 403) as f32)
            } else {
                pos2(60. + (i * 83 % 679) as f32, 78. + (i * 159 % 501) as f32)
            };
            input.events.push(Event::PointerMoved(pos));
            if (66..2450).contains(&i) {
                input.events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(
                        0.,
                        if (i / 250).is_multiple_of(2) {
                            65.
                        } else {
                            -46.
                        },
                    ),
                    modifiers: Modifiers::NONE,
                });
            }
            if (1300..2450).contains(&i) && i % 81 < 2 {
                input.events.push(Event::PointerButton {
                    pos: pos2(180., 331.),
                    button: PointerButton::Secondary,
                    pressed: i.is_multiple_of(81),
                    modifiers: Modifiers::NONE,
                });
            }
            if i >= 1300 && i % 81 == 17 {
                Popup::close_all(_ctx);
            }
        }
        if self.stage == 7 {
            input.events.push(Event::PointerMoved(pos2(680., 350.)));
            input.events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(
                    0.,
                    if (self.frames.len() / 20).is_multiple_of(2) {
                        10.
                    } else {
                        -10.
                    },
                ),
                modifiers: Modifiers::NONE,
            })
        }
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
        "MatterFlow local benchmark",
        options,
        Box::new(move |cc| {
            Ok(Box::new(Benchmark {
                app: ui::App::new(&cc.egui_ctx, false),
                start,
                at: start,
                stage: 0,
                frames: Vec::new(),
                switch: None,
                idle_frames: 0,
                dwm: [0; 5],
                previous: start,
                input: start,
                gaps: vec![],
                input_times: vec![],
                long: std::env::var_os("FLOW_MOTION").is_some(),
                steps: 0,
                duration: std::env::var("QA_SECONDS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(45),
            }))
        }),
    )
}
