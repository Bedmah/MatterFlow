//! Interactive viewer exercise. Requires an isolated loopback Mattermost.
#[path = "../src/controller.rs"]
mod controller;
#[path = "../assets/mark.rs"]
mod mark;
#[path = "../src/ui/mod.rs"]
mod ui;
use eframe::egui::*;
use std::time::{Duration, Instant};
struct Lab {
    app: ui::App,
    phase: u8,
    start: Instant,
}
impl eframe::App for Lab {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.app.render_native(ctx, frame);
        ctx.request_repaint_after(Duration::from_millis(100));
        let s = &mut self.app.state;
        if self.start.elapsed().as_secs() > 420 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if let Some(e) = s.error {
            panic!("stage {}: {e:?}", self.phase)
        }
        match self.phase {
            0 => {
                s.form.address = "http://127.0.0.1:18065".into();
                s.probe();
                self.phase = 1;
            }
            1 if s.form.site.is_some() => {
                s.form.name = "flowanna".into();
                s.form.password = std::env::var("FLOW_TEST_PASSWORD").unwrap().into();
                s.form.remember = false;
                s.login();
                self.phase = 2;
            }
            2 if s.chat.online
                && !s.chat.listing
                && !s.chat.loading
                && !s.chat.channels.is_empty() =>
            {
                let api = s.api.clone().unwrap();
                let uid = s.chat.me.id.clone();
                let team = s.chat.team.clone();
                let c = s.rt.block_on(async move {
                    let ch = api
                        .command(
                            &team,
                            &uid,
                            &matterflow::model::Command::Create(
                                "Фотоархив".into(),
                                format!("album-{:08x}", rand::random::<u32>()),
                                true,
                            ),
                        )
                        .await
                        .unwrap()
                        .unwrap();
                    for n in 0..2 {
                        let mut files = vec![];
                        for i in 0..3 {
                            let mut data = std::io::Cursor::new(Vec::new());
                            let (w, h) = [
                                (230, 2600),
                                (800, 1280),
                                (1024, 680),
                                (3840, 2160),
                                (7680, 4320),
                                (256, 256),
                            ][n * 3 + i];
                            let frame = |k: u32| {
                                image::RgbaImage::from_fn(w, h, |x, y| {
                                    let v = (x * 5 / w + y * 4 / h + k) % 3;
                                    image::Rgba(
                                        [
                                            [35, 99, 176, 255],
                                            [43, 180, 185, 225],
                                            [242, 200, 112, 255],
                                        ][v as usize],
                                    )
                                })
                            };
                            let ext = if n == 1 && i == 2 {
                                image::codecs::gif::GifEncoder::new(&mut data)
                                    .encode_frames((0..3).map(|k| {
                                        image::Frame::from_parts(
                                            frame(k),
                                            0,
                                            0,
                                            image::Delay::from_numer_denom_ms(350, 1),
                                        )
                                    }))
                                    .unwrap();
                                "gif"
                            } else {
                                frame(0)
                                    .write_to(&mut data, image::ImageFormat::Png)
                                    .unwrap();
                                "png"
                            };
                            let file = api
                                .upload(&ch.id, &format!("Palette-{n}{i}.{ext}"), data.into_inner())
                                .await
                                .unwrap();
                            files.push(file);
                        }
                        api.post_files(
                            &ch.id,
                            "Образцы палитры",
                            &format!("{uid}:{:016x}", rand::random::<u64>()),
                            "",
                            &files,
                        )
                        .await
                        .unwrap();
                    }
                    ch
                });
                s.chat.channels.insert(0, c.clone());
                s.open(c.id);
                self.phase = 3
            }
            3 if s.chat.feed.posts.len() >= 2 && !s.chat.loading => {
                println!("Ready synthetic gallery");
                self.phase = 4;
            }
            4 if s.chat.extra.viewer.is_some() => {
                println!("Viewer opened");
                self.phase = 5
            }
            5 if s.chat.extra.viewer.is_none() => {
                println!("Viewer closed");
                self.phase = 4
            }
            _ => {}
        }
    }
}
fn main() -> eframe::Result {
    // Compile-check the desktop entry points without binding this fixture to the installed client.
    let _ = (ui::paste_hook, ui::protocol::launch);
    eframe::run_native(
        "MatterFlow Media QA",
        eframe::NativeOptions {
            viewport: ViewportBuilder::default().with_inner_size([1010., 720.]),
            ..Default::default()
        },
        Box::new(|cc| {
            Ok(Box::new(Lab {
                app: ui::App::new(&cc.egui_ctx, false),
                phase: 0,
                start: Instant::now(),
            }))
        }),
    )
}
