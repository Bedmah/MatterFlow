use super::playback::{Command, Shared};
use super::*;
use std::sync::{Arc, mpsc};
use std::time::Instant;

pub(super) struct Movie {
    pub id: String,
    pub expanded: bool,
    pub seen: bool,
    pub preview: bool,
    pub failed: bool,
    started: Instant,
    last_frame: Instant,
    retry: bool,
    scrub: Option<f64>,
    job: tokio::task::JoinHandle<()>,
    tx: mpsc::Sender<Command>,
    output: Shared,
    buffer: Arc<video_stream::Buffer>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    texture: Option<TextureHandle>,
    position: f64,
    duration: f64,
    playing: bool,
    muted: bool,
    ended: bool,
}
impl Drop for Movie {
    fn drop(&mut self) {
        self.buffer.cancel();
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        self.job.abort();
    }
}
pub(super) fn valid_container(b: &[u8], ext: &str) -> bool {
    if b.len() < 12 {
        return false;
    }
    match ext {
        "mp4" | "mov" => matches!(&b[4..8], b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free"),
        "webm" | "mkv" => b.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
        "avi" => b.starts_with(b"RIFF") && &b[8..] == b"AVI ",
        _ => false,
    }
}
fn clock(s: f64) -> String {
    let n = s as u64;
    format!("{}:{:02}", n / 60, n % 60)
}
fn triangle(ui: &Ui, at: Pos2, r: f32) {
    ui.painter().add(Shape::convex_polygon(
        vec![
            at + vec2(-0.65, -1.) * r,
            at + vec2(1., 0.) * r,
            at + vec2(-0.65, 1.) * r,
        ],
        Color32::WHITE,
        Stroke::NONE,
    ));
}
impl Movie {
    #[cfg(test)] pub fn ready_for_test(&self)->bool { self.texture.is_some() && !self.failed }
    pub fn open(
        ctx: &Context,
        api: matterflow::api::Api,
        rt: &tokio::runtime::Handle,
        f: &FileInfo,
        preview: bool,
    ) -> Option<Self> {
        let (ext, mime) = f.video_format()?;
        if !(12..=512 << 20).contains(&f.size) {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        let (ready, wait) = tokio::sync::oneshot::channel();
        let (stop, cancel) = tokio::sync::oneshot::channel();
        let output = Shared::default();
        let buffer = video_stream::Buffer::new(f.size as u64, preview);
        let source = buffer.clone();
        let state = output.clone();
        let wake = ctx.clone();
        let id = f.id.clone();
        let handle = rt.clone();
        rt.spawn_blocking(move || {
            let result = handle.block_on(async {
                tokio::select! {
                    biased;
                    _=cancel=>Ok(()),
                    res=source.fill(api,id,ext,ready,&wake)=>res
                }
            });
            if let Err(err) = result {
                let mut out = state.lock().unwrap();
                out.failed = true;
                out.issue = Some(err);
                drop(out);
                source.cancel();
                wake.request_repaint();
            }
        });
        let source = buffer.clone();
        let state = output.clone();
        let wake = ctx.clone();
        let job = rt.spawn(async move {
            if wait.await.is_err() {
                return;
            }
            let fallback = state.clone();
            let redraw = wake.clone();
            if std::thread::Builder::new()
                .name("video".into())
                .spawn(move || {
                    if playback::play(source.clone(), mime, preview, rx, state.clone(), &wake)
                        .is_err()
                    {
                        state.lock().unwrap().failed = true;
                        wake.request_repaint();
                    }
                    source.cancel();
                })
                .is_err()
            {
                fallback.lock().unwrap().failed = true;
                redraw.request_repaint();
            }
        });
        Some(Self {
            id: f.id.clone(),
            expanded: false,
            seen: true,
            preview,
            failed: false,
            started: Instant::now(),
            last_frame: Instant::now(),
            retry: false,
            scrub: None,
            job,
            tx,
            output,
            buffer,
            stop: Some(stop),
            texture: None,
            position: 0.,
            duration: 0.,
            playing: !preview,
            muted: false,
            ended: false,
        })
    }
    pub fn cover(&self) -> Option<Option<ColorImage>> {
        let mut out = self.output.lock().unwrap();
        if let Some(frame) = out.frame.take() {
            return Some(Some(frame));
        }
        (out.failed || self.started.elapsed() >= Duration::from_secs(8)).then_some(None)
    }
    pub fn play_cover(&mut self) -> bool {
        if self.output.lock().unwrap().failed {
            return false;
        }
        self.toggle();
        self.seen = true;
        true
    }
    fn toggle(&mut self) {
        if self.ended {
            self.seek(0.)
        }
        self.playing = !self.playing;
        self.buffer.promote();
        self.preview = false;
        let _ = self.tx.send(Command::Play(self.playing));
    }
    fn seek(&mut self, v: f64) {
        self.position = v.clamp(0., self.duration);
        self.ended = false;
        let _ = self.tx.send(Command::Seek(self.position));
    }
    fn draw(&mut self, ui: &Ui, r: Rect, l: Lang) -> bool {
        let t = |a, b| l.t(a, b);
        let mut state = self.output.lock().unwrap();
        let frame = state.frame.take();
        self.failed = state.failed;
        let issue = state.issue;
        if std::mem::take(&mut state.ended) {
            self.playing = false;
            self.ended = true;
        }
        if frame.is_some() {
            self.position = self.scrub.unwrap_or(state.position);
            self.last_frame = Instant::now();
            self.duration = state.duration.max(0.);
        }
        drop(state);
        if let Some(frame) = frame {
            match &mut self.texture {
                Some(tex) => tex.set(frame, TextureOptions::LINEAR),
                None => {
                    self.texture = Some(ui.ctx().load_texture(
                        "video",
                        frame,
                        TextureOptions::LINEAR,
                    ))
                }
            }
        }
        let painter = ui.painter();
        painter.rect_filled(r, 9, Color32::from_rgb(12, 18, 29));
        if let Some(tex) = &self.texture {
            let size = tex.size_vec2();
            let scale = (r.width() / size.x).min(r.height() / size.y);
            Image::new(tex)
                .corner_radius(8)
                .paint_at(ui, Rect::from_center_size(r.center(), size * scale));
        }
        if self.failed {
            painter.rect_filled(r, 9, Color32::from_black_alpha(180));
            truncated(
                ui,
                r.left_center() + vec2(12., 0.),
                {
                    use matterflow::api::Error::*;
                    match issue {
                        Some(Unauthorized | Expired | Forbidden | Missing) => {
                            t("Видео недоступно · Повторить", "Video unavailable · Retry")
                        }
                        Some(Network | Timeout | Server(_)) => {
                            t("Связь прервана · Повторить", "Connection lost · Retry")
                        }
                        Some(LocalFile) => t("Ошибка буфера · Повторить", "Buffer error · Retry"),
                        Some(Rate(_)) => t("Повторите позже", "Retry later"),
                        _ => t("Ошибка видео · Повторить", "Video error · Retry"),
                    }
                },
                font(13.),
                Color32::WHITE,
                r.width() - 24.,
            );
        } else if self.texture.is_none() {
            let n = (100. * self.buffer.metrics().0) as u64;
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                if n < 100 {
                    format!("{}  {n}%", t("Буферизация", "Buffering"))
                } else {
                    t("Открываем…", "Opening…").into()
                },
                font(14.),
                Color32::WHITE,
            );
        }
        if self.texture.is_some() && self.playing && !self.failed && self.buffer.metrics().1 {
            let delay = Duration::from_millis(350);
            if self.last_frame.elapsed() >= delay {
                let badge = Rect::from_center_size(r.center(), vec2(128., 30.));
                painter.rect_filled(badge, 14, Color32::from_black_alpha(188));
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    t("Буферизация…", "Buffering…"),
                    font(13.),
                    Color32::WHITE,
                );
            } else {
                ui.ctx()
                    .request_repaint_after(delay.saturating_sub(self.last_frame.elapsed()));
            }
        }
        let click = |rect: Rect, key: &str| {
            ui.interact(rect, ui.id().with(("movie", key)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
        };
        let white = Color32::WHITE;
        let full = self.expanded;
        let ready = self.texture.is_some() && !self.failed;
        let bar = if ready && !self.preview { 34. } else { 0. };
        let body = click(
            Rect::from_min_max(r.min, pos2(r.right(), r.bottom() - bar)),
            "body",
        );
        if ready && !self.playing {
            painter.circle_filled(r.center(), 21., Color32::from_black_alpha(170));
            triangle(ui, r.center(), 10.);
        }
        if self.failed && body.clicked() {
            self.retry = true;
            self.expanded = false;
            ui.ctx().request_repaint();
        } else if (ready || self.preview) && body.clicked() {
            self.toggle()
        }
        if ready && bar > 0. {
            let y = r.bottom() - 16.;
            painter.rect_filled(
                place(r.left(), y - 18., r.width(), 34.),
                5,
                Color32::from_black_alpha(192),
            );
            let x = r.left() + 15.;
            let hit = |x: f32, key: &str| {
                click(Rect::from_center_size(pos2(x, y), vec2(28., 30.)), key).clicked()
            };
            if self.playing {
                for dx in [-4., 2.] {
                    painter.rect_filled(place(x + dx, y - 6., 3., 12.), 1, white);
                }
            } else {
                triangle(ui, pos2(x, y), 6.5);
            }
            if hit(x, "play") {
                self.toggle()
            }
            let end = r.right() - 15.;
            let time = if r.width() > 310. {
                format!("{} / {}", clock(self.position), clock(self.duration))
            } else {
                String::new()
            };
            let tw = if time.is_empty() { 0. } else { 93. };
            painter.text(
                pos2(end - 47., y),
                Align2::RIGHT_CENTER,
                time,
                font(12.),
                white,
            );
            let line = place(x + 20., y - 2., (end - 49. - tw - x - 20.).max(8.), 4.);
            painter.rect_filled(line, 2, Color32::from_white_alpha(65));
            for (lo, hi) in self.buffer.ranges() {
                let x = |a: u64| line.left() + line.width() * (a as f32 / self.buffer.size as f32);
                painter.rect_filled(
                    place(x(lo), line.top(), x(hi) - x(lo), line.height()),
                    2,
                    Color32::from_white_alpha(116),
                );
            }
            let mut active = line;
            active.max.x = active.min.x
                + active.width() * (self.position / self.duration.max(0.01)).clamp(0., 1.) as f32;
            painter.rect_filled(active, 2, acc_color());
            painter.circle_filled(active.right_center(), 4., white);
            let seek = ui
                .interact(
                    line.expand2(vec2(3., 11.)),
                    ui.id().with("seek"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if (seek.dragged() || seek.drag_stopped() || seek.clicked())
                && let Some(at) = seek.interact_pointer_pos()
            {
                let target =
                    ((at.x - line.left()) / line.width()).clamp(0., 1.) as f64 * self.duration;
                self.scrub = Some(target);
                self.position = target;
            }
            if (seek.drag_stopped() || seek.clicked() || !ui.input(|i| i.pointer.primary_down()))
                && let Some(target) = self.scrub.take()
            {
                self.seek(target)
            }
            let vol = pos2(end - 29., y);
            mark(ui, vol, "volume-2", 17., white);
            if self.muted {
                painter.line_segment(
                    [vol - vec2(7., 7.), vol + vec2(7., 7.)],
                    Stroke::new(2_f32, white),
                );
            }
            if hit(end - 29., "mute") {
                self.muted = !self.muted;
                let _ = self.tx.send(Command::Mute(self.muted));
            }
            mark(
                ui,
                pos2(end, y),
                if full {
                    "chevron-down"
                } else {
                    "panels-top-left"
                },
                18.,
                white,
            );
            if hit(end, "expand") {
                self.expanded = !full
            }
            if full {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
                    self.toggle()
                }
                for (key, dt) in [(Key::ArrowLeft, -5.), (Key::ArrowRight, 5.)] {
                    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                        self.seek(self.position + dt)
                    }
                }
            }
        }
        let close = Rect::from_center_size(r.right_top() + vec2(-17., 17.), Vec2::splat(28.));
        painter.circle_filled(close.center(), 13., Color32::from_black_alpha(165));
        mark(ui, close.center(), "x", 16., white);
        click(close, "stop")
            .on_hover_text(t("Закрыть", "Close"))
            .clicked()
    }
}

pub(super) fn card(
    ui: &Ui,
    m: &mut media::Media,
    f: &FileInfo,
    r: Rect,
    l: Lang,
    allow_cover: bool,
) {
    let t = |a, b| l.t(a, b);
    let allowed = f.video_format().is_some() && (1..=512 << 20).contains(&f.size);
    if let Some(player) = m.movie.as_mut().filter(|v| v.id == f.id) {
        player.seen = true;
        if !player.expanded {
            if player.draw(ui, r, l) {
                m.movie = None;
            } else if player.retry {
                m.start_clip(ui.ctx(), f, false);
            }
            return;
        }
    }
    let id = ui.id().with(("poster", &f.id));
    let b = ui.interact(
        r,
        id,
        if allowed {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if cfg!(test){ui.ctx().data_mut(|d|d.insert_temp(Id::new("qa_preview_video"),r));}
    let p = ui.painter();
    p.rect_filled(r, 9, Color32::from_rgb(25, 40, 61));
    let shown = ui.clip_rect().intersect(r);
    let cover = if allowed && allow_cover {
        m.video_cover(
            ui,
            f,
            shown.height() >= r.height().min(64.) && shown.width() > 24.,
        )
    } else {
        None
    };
    if let Some((texture, size)) = cover {
        let scale = (r.width() / size.x).min(r.height() / size.y);
        Image::new((texture, size))
            .corner_radius(9)
            .paint_at(ui, Rect::from_center_size(r.center(), size * scale));
    }
    if allowed {
        p.circle_filled(
            r.center(),
            22.,
            if b.hovered() {
                button_color()
            } else {
                Color32::from_black_alpha(155)
            },
        );
        triangle(ui, r.center(), 10.);
        if b.clicked() {
            m.start_clip(ui.ctx(), f, false);
        }
        b.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(t("Воспроизвести видео", "Play video"));
    } else {
        truncated(
            ui,
            r.left_center() + vec2(12., 0.),
            t("Скачайте для просмотра", "Download to watch"),
            font(13.),
            Color32::WHITE,
            r.width() - 24.,
        );
    }
}
impl App {
    pub(super) fn video_overlay(&mut self, ctx: &Context) {
        let Some(movie) = &mut self.media.movie else {
            return;
        };
        if !movie.seen || movie.preview && movie.started.elapsed().as_secs() > 45 {
            self.media.movie = None;
            return;
        }
        movie.seen = false;
        if movie.expanded {
            movie.seen = true;
            let modal = Modal::new(Id::new("cinema"))
                .frame(Frame::NONE)
                .backdrop_color(Color32::from_black_alpha(235))
                .show(ctx, |ui| {
                    let (r, _) = ui.allocate_exact_size(
                        (ctx.content_rect().size() - Vec2::splat(28.)).max(vec2(180., 125.)),
                        Sense::hover(),
                    );
                    movie.draw(ui, r, self.lang)
                });
            if modal.inner || modal.should_close() {
                movie.expanded = false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_containers_and_local_cleanup() {
        let mut f = FileInfo {
            name: "test.MP4".into(),
            mime_type: "application/octet-stream".into(),
            ..Default::default()
        };
        assert!(f.video() && !f.picture());
        let (ext, _) = f.video_format().unwrap();
        assert!(!valid_container(b"#EXTM3U\ninvalid playlist", ext));
        assert!(valid_container(b"\0\0\0\x18ftypisom", ext));
        assert!(!valid_container(b"\0\0\0\x18ftypisom", "webm"));
        f.name = "movie.mp4.exe".into();
        assert!(!f.video());
        assert_eq!(clock(123.4), "2:03");
    }
}

#[cfg(any(test,all(feature="mac-media-check",target_os="macos")))]
pub(crate) mod stream_qa {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    pub(crate) fn run(name: &str, ranged: bool, poster: bool) {
        let dir = std::env::var_os("MF_VIDEO_QA").unwrap();
        let data = Arc::new(std::fs::read(std::path::Path::new(&dir).join(name)).unwrap());
        let size = data.len();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = matterflow::api::Api::new(&format!("http://{}", listener.local_addr().unwrap()))
            .unwrap();
        let sent = Arc::new(AtomicU64::default());
        let count = sent.clone();
        let _server = std::thread::spawn(move || {
            listener.set_nonblocking(true).unwrap();
            let start = Instant::now();
            while start.elapsed().as_secs() < 30 && Arc::strong_count(&count) > 1 {
                let Ok((mut client, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let data = data.clone();
                let count = count.clone();
                std::thread::spawn(move || {
                    let mut range = None;
                    let mut input = BufReader::new(&client);
                    loop {
                        let mut line = String::new();
                        if input.read_line(&mut line).unwrap_or_default() == 0 {
                            return;
                        }
                        if line.trim().is_empty() {
                            break;
                        }
                        if let Some(raw) = line
                            .trim()
                            .to_ascii_lowercase()
                            .strip_prefix("range: bytes=")
                        {
                            let (a, b) = raw.split_once('-').unwrap();
                            range = Some((
                                a.parse::<usize>().unwrap(),
                                b.parse::<usize>().unwrap_or(size - 1).min(size - 1),
                            ));
                        }
                    }
                    let (a, b) = if let Some((a, b)) = range.filter(|_| ranged) {
                        let _ = write!(
                            client,
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{size}\r\n"
                        );
                        (a, b)
                    } else {
                        let _ = write!(client, "HTTP/1.1 200 OK\r\n");
                        (0, size - 1)
                    };
                    let _ = write!(
                        client,
                        "Content-Length: {}\r\nConnection: close\r\nContent-Type: video/mp4\r\n\r\n",
                        b - a + 1
                    );
                    for bytes in data[a..=b].chunks(65536) {
                        std::thread::sleep(Duration::from_millis(65));
                        if client.write_all(bytes).is_err() {
                            break;
                        }
                        count.fetch_add(bytes.len() as u64, Ordering::Relaxed);
                    }
                });
            }
        });
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let info = FileInfo {
            id: "x".repeat(26),
            size: size as i64,
            name: "test.mp4".into(),
            mime_type: "video/mp4".into(),
            ..Default::default()
        };
        let start = Instant::now();
        let mut movie = Movie::open(&Context::default(), api, rt.handle(), &info, poster).unwrap();
        let frame = |min: f64, max: f64| {
            let wait = Instant::now();
            loop {
                let mut out = movie.output.lock().unwrap();
                assert!(
                    !out.failed,
                    "{name} decode failed after {:?} at {} bytes",
                    start.elapsed(),
                    sent.load(Ordering::Relaxed)
                );
                if out.frame.is_some() && out.position >= min && out.position < max {
                    let image = out.frame.take().unwrap();
                    assert!(image.pixels.iter().any(|c| c.r() > 100));
                    if poster && min == 0. {
                        assert!(image.size[0] <= 640);
                    }
                    return (out.position, out.duration);
                }
                drop(out);
                assert!(wait.elapsed().as_secs() < 14, "no frame {name} at {min}, bytes {}, last {}, issue {:?}",sent.load(Ordering::Relaxed),movie.output.lock().unwrap().position, movie.buffer.metrics());
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let (p, d) = frame(0., 1.);
        let first = sent.load(Ordering::Relaxed);
        let first_ms = start.elapsed().as_millis();
        if poster {
            assert!(sent.load(Ordering::Relaxed) <= 2 << 20);
            movie.buffer.promote();
            movie.tx.send(Command::Play(true)).unwrap();
            frame(0.15, 1.);
        }
        println!(
            "{name} ranged={ranged} first={}ms, {first}/{size}, position={p} duration={d}",
            first_ms
        );
        assert!(d > 15.0 && first < size as u64);
        let _ = movie.tx.send(Command::Seek(15.));
        let (p, _) = frame(15.15, 19.);
        println!("seek position={p} at {}ms", start.elapsed().as_millis());
        movie.tx.send(Command::Seek(0.)).unwrap();
        frame(0.15, 1.);
        movie.playing = false;
        drop(movie);
    }
    #[test]
    #[ignore = "requires local synthetic MP4 fixtures and a running main event loop"]
    fn native_video_stream() {
        run("front.mp4", true, false);
        run("tail.mp4", true, false);
        run("front.mp4", false, false);
    }
    #[test]
    #[ignore = "requires local synthetic MP4 fixtures and a running main event loop"]
    fn native_video_covers() {
        run("front.mp4", true, true);
        run("tail.mp4", true, true);
        run("front.mp4", false, true);
    }
}
