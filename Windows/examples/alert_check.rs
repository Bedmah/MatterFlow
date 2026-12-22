//! One real direct message on the local server. No synthetic Shell callbacks.
#[path = "../src/controller.rs"]
mod controller;
#[path = "../assets/mark.rs"]
mod mark;
#[path = "../src/ui/mod.rs"]
mod ui;
use eframe::egui::*;
use std::time::{Duration, Instant};
const LOCAL: &str = "http://127.0.0.1:18065";
const BODY: &str = "**MatterFlow QA** · Проверка уведомления Windows";
struct Lab {
    app: ui::App,
    phase: u8,
    start: Instant,
}
impl eframe::App for Lab {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.app.render_native(ctx, frame);
        ctx.request_repaint_after(Duration::from_millis(100));
        if self.start.elapsed().as_secs() > 48 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let s = &mut self.app.state;
        if let Some(e) = s.error {
            panic!("stage {}: {e:?}", self.phase)
        }
        match self.phase {
            0 => {
                self.app.dock.cfg.preview_mode = Some(0);
                s.form.address = LOCAL.into();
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
                if let Some(ch) = s.chat.channels.iter().find(|ch| ch.name == "design") {
                    s.open(ch.id.clone())
                }
                let recipient = s.chat.me.id.clone();
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                s.rt.spawn(async move {
                    tokio::time::sleep(Duration::from_secs(4)).await;
                    let (a, user) = matterflow::api::Api::new(LOCAL)
                        .unwrap()
                        .login(
                            "flowivan",
                            &std::env::var("FLOW_TEST_PASSWORD").unwrap(),
                            "",
                        )
                        .await
                        .unwrap();
                    let ch = a.direct(&user.id, &recipient).await.unwrap();
                    a.send(
                        &ch.id,
                        BODY,
                        &format!("{}:{}", user.id, rand::random::<u64>()),
                        "",
                    )
                    .await
                    .unwrap();
                    a.logout().await.unwrap();
                    println!("Local direct post sent");
                });
                self.phase = 3;
            }
            3 if s.chat.active().is_some_and(|c| c.kind == "D")
                && s.chat.feed.posts.iter().any(|p| p.message == BODY) =>
            {
                println!("Opened the DM containing the notification post");
                s.logout(None);
                self.phase = 4;
            }
            3 if self.start.elapsed().as_secs() > 36 => {
                println!("No activation observed");
                s.logout(None);
                self.phase = 4;
            }
            4 if !s.form.busy => ctx.send_viewport_cmd(ViewportCommand::Close),
            _ => {}
        }
    }
}
fn main() -> eframe::Result {
    // Compile-check the desktop entry points without binding this fixture to the installed client.
    let _ = (ui::paste_hook, ui::protocol::launch);
    eframe::run_native(
        "MatterFlow QA",
        eframe::NativeOptions::default(),
        Box::new(|cc| {
            Ok(Box::new(Lab {
                app: ui::App::new(&cc.egui_ctx, false),
                phase: 0,
                start: Instant::now(),
            }))
        }),
    )
}
