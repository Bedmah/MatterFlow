use super::*;
use image::{AnimationDecoder, ImageReader};
use std::{collections::HashMap, io::Cursor, time::Instant};
use tokio::{sync::mpsc, task::JoinHandle};
pub(super) fn visible_viewport(ctx: &Context) -> bool {
    !(ctx.viewport_id() == ViewportId::ROOT && in_tray())
        && !ctx.input(|i| i.viewport().minimized == Some(true))
}

type Frames = Vec<(ColorImage, Duration)>;
type Packet = (MediaKey, Option<Frames>);
struct Item {
    last: Instant,
    frames: Vec<(TextureHandle, Duration)>,
    frame: usize,
    deadline: Instant,
    cost: usize,
}
pub(super) struct Media {
    items: HashMap<MediaKey, Item>,
    pub poster: Option<super::video::Movie>,
    pub movie: Option<super::video::Movie>,
    tx: mpsc::Sender<Packet>,
    rx: mpsc::Receiver<Packet>,
    jobs: HashMap<MediaKey, JoinHandle<()>>,
    epoch: (u64, u64),
    api: Option<matterflow::api::Api>,
    runtime: Option<tokio::runtime::Handle>,
    bytes: usize,
}
impl Default for Media {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel(8);
        Self {
            items: Default::default(),
            poster: None,
            movie: None,
            tx,
            rx,
            jobs: Default::default(),
            epoch: (0, 0),
            api: None,
            runtime: None,
            bytes: 0,
        }
    }
}
impl Drop for Media {
    fn drop(&mut self) {
        for job in self.jobs.values() {
            job.abort()
        }
    }
}
pub(super) fn decode(key: &MediaKey, data: &[u8]) -> Option<Frames> {
    decode_image(key, data, false)
}

// An original used as a fallback can be a highly compressible 4K screenshot.
// Keep the requested preview size, but allow one larger decode at a time.
fn decode_image(key: &MediaKey, data: &[u8], original: bool) -> Option<Frames> {
    let full = matches!(key, MediaKey::Full(_));
    let pixels = if full { 36_000_000 } else if original { 12_582_912 } else { 4_194_304 };
    let allocation = if full { 256 << 20 } else if original { 64 << 20 } else { 16 << 20 };
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(if full { 32768 } else { 8192 });
    limits.max_image_height = Some(if full { 32768 } else { 8192 });
    limits.max_alloc = Some(allocation);
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits.clone());
    if (full || matches!(key, MediaKey::Emoji(_) | MediaKey::Named(_)))
        && reader.format() == Some(image::ImageFormat::Gif)
    {
        use image::ImageDecoder;
        let mut gif = image::codecs::gif::GifDecoder::new(Cursor::new(data)).ok()?;
        gif.set_limits(limits).ok()?;
        let (w, h) = gif.dimensions();
        let cost = w as usize * h as usize * 4;
        let cap = if full { 32 << 20 } else { 2 << 20 };
        if cost == 0 || cost > cap {
            return None;
        }
        let mut output = Vec::new();
        for frame in gif.into_frames().take((cap / cost).min(160)) {
            let frame = frame.ok()?;
            let (n, d) = frame.delay().numer_denom_ms();
            output.push((
                ColorImage::from_rgba_unmultiplied(
                    [w as usize, h as usize],
                    frame.buffer().as_raw(),
                ),
                Duration::from_millis((n / d.max(1)).max(25) as u64),
            ));
        }
        return Some(output);
    }
    use image::ImageDecoder;
    let decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > pixels
        || decoder.total_bytes() > allocation.min(160 << 20)
    {
        return None;
    }
    let img = image::DynamicImage::from_decoder(decoder).ok()?;
    let side = match key {
        MediaKey::Avatar(..) => 144,
        MediaKey::Emoji(_) | MediaKey::Named(_) | MediaKey::Standard(_) => 72,
        MediaKey::Preview(_) => 840,
        MediaKey::Thumbnail(_) => 360,
        MediaKey::Full(_) => 32768,
    };
    let img = if img.width().max(img.height()) > side {
        img.thumbnail(side, side)
    } else {
        img
    };
    let px = img.into_rgba8();
    let (w, h) = px.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    Some(vec![(
        ColorImage::from_rgba_unmultiplied([w as usize, h as usize], px.as_raw()),
        Duration::ZERO,
    )])
}
async fn load_media(api: &matterflow::api::Api, key: &MediaKey, original: bool) -> Option<Frames> {
    let second = match key {
        MediaKey::Preview(id) => Some(MediaKey::Thumbnail(id.clone())),
        MediaKey::Thumbnail(id) => Some(MediaKey::Preview(id.clone())),
        _ => None,
    };
    for choice in std::iter::once(key).chain(second.as_ref()) {
        let data = match api.media(choice).await {
            Ok(data) => data,
            Err(Error::Missing | Error::TooLarge | Error::Rejected(400 | 415 | 422)) => continue,
            Err(_) => return None,
        };
        let k = key.clone();
        let frames = tokio::task::spawn_blocking(move || decode(&k, &data))
            .await
            .ok()
            .flatten();
        if frames.as_ref().is_some_and(|v| !v.is_empty()) {
            return frames;
        }
    }
    if original && let MediaKey::Preview(id) | MediaKey::Thumbnail(id) = key {
        let data = api.small_picture(id).await.ok()?;
        let k = key.clone();
        // Keep the permit in the worker even if the request is cancelled while decoding.
        static ORIGINAL: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let permit = ORIGINAL.acquire().await.ok()?;
        return tokio::task::spawn_blocking(move || {
            let _permit = permit;
            decode_image(&k, &data, true)
        })
        .await
        .ok()
        .flatten();
    }
    None
}
impl Media {
    pub fn poll(&mut self, ctx: &Context, s: &Controller) {
        let epoch = (s.serial_session, s.chat.extra.generation);
        if epoch != self.epoch {
            *self = Self::default();
            self.epoch = epoch;
        }
        self.api = s.api.clone();
        self.runtime = Some(s.rt.handle().clone());
        self.poll_cover(ctx);
        while let Ok((key, frames)) = self.rx.try_recv() {
            self.jobs.remove(&key);
            self.cache(ctx, key, frames, Some(s));
        }
    }
    #[cfg(test)]
    pub(super) fn fixture_image(&mut self, ctx: &Context, key: MediaKey, image: ColorImage) {
        self.cache(ctx, key, Some(vec![(image, Duration::ZERO)]), None)
    }
    fn cache(&mut self, ctx: &Context, key: MediaKey, frames: Option<Frames>, owner: Option<&Controller>) {
        if let Some(prev) = self.items.remove(&key) {
            self.bytes -= prev.cost;
        }
        let mut cost = 0;
        let frames = frames.unwrap_or_default().into_iter().map(|(img, d)| {
            let img = std::sync::Arc::new(img);
            if cost == 0 && matches!(key, MediaKey::Avatar(..))
                && let Some(s) = owner {
                s.portraits.put(s.serial_session, key.clone(), img.clone());
            }
            cost += img.pixels.len() * 4;
            (ctx.load_texture("local media", ImageData::Color(img), TextureOptions::LINEAR), d)
        }).collect();
        let now = Instant::now();
        self.items.insert(
            key,
            Item {
                last: now,
                frames,
                frame: 0,
                deadline: now,
                cost,
            },
        );
        self.bytes += cost;
        while self.items.len() > 256 || self.bytes > 52 << 20 {
            let Some(k) = self
                .items
                .iter()
                .min_by_key(|(_, v)| v.last)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(item) = self.items.remove(&k) {
                self.bytes -= item.cost;
            }
        }
    }
    // Posters share the session's bounded texture cache, never a disk cache.
    pub fn video_cover(
        &mut self,
        ui: &Ui,
        f: &FileInfo,
        visible: bool,
    ) -> Option<(TextureId, Vec2)> {
        let now = Instant::now();
        let key = MediaKey::Preview(f.id.clone());
        if let Some(item) = self.items.get_mut(&key) {
            if let Some((tex, _)) = item.frames.first() {
                item.last = now;
                return Some((tex.id(), tex.size_vec2()));
            }
        }
        let ctx = ui.ctx();
        if !visible
            || self.movie.is_some()
            || !visible_viewport(ui.ctx())
            || !ctx.input(|i| i.focused)
        {
            return None;
        }
        if let Some(p) = &mut self.poster {
            if p.id == f.id {
                p.seen = true;
            }
            return None;
        }
        let marker = ui.id().with(("poster-delay", &f.id, self.epoch));
        let frame = ctx.cumulative_frame_nr();
        let elapsed = ctx.data_mut(|d| {
            let v = d.get_temp_mut_or_insert_with(marker, || (frame, now));
            if frame > v.0 + 1 {
                v.1 = now;
            }
            v.0 = frame;
            now.duration_since(v.1)
        });
        let delay = Duration::from_millis(220);
        if elapsed < delay {
            ctx.request_repaint_after(delay - elapsed);
            return None;
        }
        if f.has_preview_image && !self.items.contains_key(&key) {
            return self.texture(ctx, key);
        }
        if self
            .items
            .get(&MediaKey::Thumbnail(f.id.clone()))
            .is_some_and(|v| v.last.elapsed().as_secs() < 120)
        {
            return None;
        }
        let api = self.api.as_ref()?;
        let rt = self.runtime.as_ref()?;
        self.poster = super::video::Movie::open(ctx, api.clone(), rt, f, true);
        ctx.request_repaint_after(Duration::from_secs(8));
        None
    }
    #[cfg(test)]
    pub fn has_cover(&self, id: &str) -> bool {
        self.items
            .get(&MediaKey::Preview(id.into()))
            .is_some_and(|item| !item.frames.is_empty())
    }
    fn poll_cover(&mut self, ctx: &Context) {
        let Some(p) = &mut self.poster else { return };
        if !std::mem::take(&mut p.seen) {
            self.poster = None;
            ctx.request_repaint();
            return;
        }
        let Some(frame) = p.cover() else { return };
        let key = if frame.is_some() {
            MediaKey::Preview(p.id.clone())
        } else {
            MediaKey::Thumbnail(p.id.clone())
        };
        self.poster = None;
        self.cache(ctx, key, frame.map(|img| vec![(img, Duration::ZERO)]), None);
        ctx.request_repaint();
    }
    pub fn start_clip(&mut self, ctx: &Context, f: &FileInfo, poster: bool) {
        if let Some(mut pending) = self.poster.take()
            && pending.id == f.id
            && !poster
            && pending.play_cover()
        {
            self.movie = Some(pending);
            return;
        }
        if let (Some(api), Some(rt)) = (&self.api, &self.runtime) {
            self.movie = super::video::Movie::open(ctx, api.clone(), rt, f, poster);
        }
    }
    pub fn texture(&mut self, ctx: &Context, key: MediaKey) -> Option<(TextureId, Vec2)> {
        self.fetch(ctx, key, false)
    }
    pub fn failed(&self, key: &MediaKey) -> bool {
        self.items.get(key).is_some_and(|v| v.frames.is_empty())
    }
    pub fn retry(&mut self, ctx: &Context, key: &MediaKey) {
        if self.failed(key) {
            self.items.remove(key);
            ctx.request_repaint();
        }
    }
    pub fn picture(
        &mut self,
        ctx: &Context,
        key: &MediaKey,
        f: &FileInfo,
    ) -> Option<(TextureId, Vec2)> {
        self.fetch(
            ctx,
            key.clone(),
            f.picture() && (1..=3 << 20).contains(&f.size),
        )
    }
    fn fetch(&mut self, ctx: &Context, key: MediaKey, original: bool) -> Option<(TextureId, Vec2)> {
        let now = Instant::now();
        #[cfg(feature = "lab")]
        if self
            .api
            .as_ref()
            .is_some_and(|a| a.base == "http://127.0.0.1:18065")
            && let MediaKey::Thumbnail(id) | MediaKey::Preview(id) = &key
            && id.starts_with("case-")
            && !self.items.contains_key(&key)
        {
            let size = match id.as_str() {
                "case-wide" => [320, 180],
                "case-small" => [54, 44],
                _ => [96, 96],
            };
            let [w, h] = size;
            let mut img = ColorImage::filled(size, Color32::WHITE);
            for y in 0..h {
                for x in 0..w {
                    let u = x as f32 / w as f32;
                    let v = y as f32 / h as f32;
                    img[(x, y)] = if (u - 0.65).hypot((v - 0.38) * h as f32 / w as f32) < 0.093 {
                        Color32::from_rgb(255, 230, 167)
                    } else if v > 0.81 + (u * 8.).cos() * 0.13 {
                        if graphite::active() {
                            selected_color()
                        } else {
                            Color32::from_rgb(32, 58, 87)
                        }
                    } else if v > 0.61 + (u * 9.).sin() * 0.16 {
                        Color32::from_rgb(67, 107, 143)
                    } else {
                        Color32::from_rgb((93. + 155. * v) as u8, (110. + 80. * v) as u8, 181)
                    };
                }
            }
            let tx = ctx.load_texture("fixture", img, TextureOptions::LINEAR);
            self.items.insert(
                key.clone(),
                Item {
                    last: now,
                    frames: vec![(tx, Duration::ZERO)],
                    frame: 0,
                    deadline: now,
                    cost: 0,
                },
            );
        }
        if self
            .items
            .get(&key)
            .is_some_and(|v| v.frames.is_empty() && v.last.elapsed().as_secs() > 90)
        {
            self.items.remove(&key);
        }
        if let Some(item) = self.items.get_mut(&key) {
            if item.frames.is_empty() {
                return None;
            }
            item.last = now;
            if item.frames.len() > 1 && visible_viewport(ctx) {
                if item.deadline <= now {
                    item.frame = (item.frame + 1) % item.frames.len();
                    item.deadline = now + item.frames[item.frame].1
                }
                ctx.request_repaint_after(item.deadline - now);
            }
            let texture = &item.frames[item.frame].0;
            return Some((texture.id(), texture.size_vec2()));
        }
        if self.jobs.contains_key(&key) || self.jobs.len() >= 6 || !visible_viewport(ctx) {
            return None;
        }
        let api = self.api.clone()?;
        let ctx = ctx.clone();
        let tx = self.tx.clone();
        let k = key.clone();
        let job = self.runtime.as_ref()?.spawn(async move {
            let frames = load_media(&api, &k, original).await;
            if tx.send((k, frames)).await.is_ok() {
                ctx.request_repaint()
            }
        });
        self.jobs.insert(key, job);
        None
    }
    pub fn face(&mut self, ui: &Ui, center: Pos2, r: f32, u: &User, status: Option<&String>) {
        if let Some((id, _)) = self.texture(
            ui.ctx(),
            MediaKey::Avatar(u.id.clone(), u.last_picture_update),
        ) {
            let rect = Rect::from_center_size(center, Vec2::splat(2. * r));
            Image::new((id, rect.size()))
                .corner_radius(r as u8)
                .paint_at(ui, rect)
        } else {
            chats::avatar(ui, center, r, &u.title(), &u.id)
        }
        if let Some(color) = status.and_then(|s| match s.as_str() {
            "online" => Some(ok_color()),
            "away" => Some(Color32::from_rgb(240, 175, 63)),
            "dnd" | "ooo" => Some(bad_color()),
            _ => None,
        }) {
            let pos = center + Vec2::splat(r * 0.72);
            ui.painter().circle_filled(pos, 5.5, surface_color());
            ui.painter().circle_filled(pos, 4., color);
        }
    }
}

// A bounded CPU copy of decoded avatars for notification attachments, scoped to one controller.
type Portrait = (u64,MediaKey,std::sync::Arc<ColorImage>);
#[derive(Default)]
pub(crate) struct Portraits(std::sync::Mutex<std::collections::VecDeque<Portrait>>);
impl Portraits {
    pub(super) fn put(&self,rev:u64,key:MediaKey,img:std::sync::Arc<ColorImage>){
        if let Ok(mut cache)=self.0.lock() {
            cache.retain(|(session,k,_)|*session==rev && *k!=key);
            cache.truncate(95);
            cache.push_front((rev,key,img));
        }
    }
    pub(super) fn get(&self,rev:u64,key:&MediaKey)->Option<std::sync::Arc<ColorImage>>{
        let mut cache=self.0.lock().ok()?;
        let i=cache.iter().position(|(session,k,_)|*session==rev && k==key)?;
        let item=cache.remove(i)?;
        let img=item.2.clone();
        cache.push_front(item);
        Some(img)
    }
}
#[test]
fn media26_http_fallback() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let fid = "f".repeat(26);
    for (first, original, replies, success) in [
        ("thumbnail", false, vec![404, 200], true),
        ("preview", true, vec![200, 404, 200], true),
        ("preview", false, vec![404, 404], false),
        ("preview", true, vec![403], false),
        ("thumbnail", true, vec![401], false),
        ("preview", true, vec![429], false),
        ("preview", true, vec![404, 403], false),
        ("preview", true, vec![500], false),
        ("preview", true, vec![404, 404, 404], false),
        ("preview", true, vec![200, 200], true),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = matterflow::api::Api::new(&format!("http://{}", listener.local_addr().unwrap()))
            .unwrap();
        let key = if first == "thumbnail" {
            MediaKey::Thumbnail(fid.clone())
        } else {
            MediaKey::Preview(fid.clone())
        };
        let prefix = format!("GET /api/v4/files/{fid}");
        let server = std::thread::spawn(move || {
            let mut img = std::io::Cursor::new(Vec::new());
            image::RgbaImage::new(15, 9)
                .write_to(&mut img, image::ImageFormat::Png)
                .unwrap();
            listener.set_nonblocking(true).unwrap();
            let start = Instant::now();
            for (i, &status) in replies.iter().enumerate() {
                let mut s = loop {
                    if let Ok((s, _)) = listener.accept() {
                        break s;
                    }
                    assert!(start.elapsed().as_secs() < 5, "did not request {i}");
                    std::thread::sleep(Duration::from_millis(4));
                };
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut buf = [0; 4096];
                let mut len = 0;
                while !buf[..len].windows(4).any(|s| s == b"\r\n\r\n") {
                    let n = s.read(&mut buf[len..]).unwrap();
                    assert!(n > 0);
                    len += n
                }
                let suffix = match i {
                    0 => format!("/{first}"),
                    1 if first == "thumbnail" => "/preview".into(),
                    1 => "/thumbnail".into(),
                    _ => String::new(),
                };
                assert!(
                    String::from_utf8_lossy(&buf[..len])
                        .starts_with(&format!("{prefix}{suffix} HTTP/"))
                );
                let body: &[u8] = if success && i + 1 == replies.len() {
                    img.get_ref()
                } else {
                    b"bad image"
                };
                write!(
                    s,
                    "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                s.write_all(body).unwrap();
            }
            std::thread::sleep(Duration::from_millis(75));
            assert!(
                listener.accept().is_err(),
                "unexpected fallback after terminal response"
            );
        });
        let result = rt.block_on(load_media(&api, &key, original));
        server.join().unwrap();
        assert_eq!(result.map(|v| v[0].0.size), success.then_some([15, 9]));
    }
}

#[test]
fn notification_portrait_cache_is_scoped_and_bounded() {
    let c=Portraits::default();
    let img=std::sync::Arc::new(ColorImage::filled([4,4],Color32::WHITE));
    let key=|i|MediaKey::Avatar(format!("qa-{i}"),7);
    for i in 0..96 {c.put(2,key(i),img.clone())}
    assert!(std::sync::Arc::ptr_eq(&img,&c.get(2,&key(0)).unwrap()));
    assert!(c.get(3,&key(0)).is_none());
    c.put(2,key(96),img.clone());
    assert!(c.get(2,&key(1)).is_none() && c.get(2,&key(0)).is_some());
    c.put(3,key(4),img);
    assert!(c.get(2,&key(0)).is_none());
}
#[test]
fn media26_server_emoji_not_in_catalog() {
    use std::{io::Write, net::TcpListener};
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api =
        matterflow::api::Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let server = std::thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let start = Instant::now();
        let mut img = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(44, 23)
            .write_to(&mut img, image::ImageFormat::Png)
            .unwrap();
        let eid = "e".repeat(26);
        let desc = serde_json::json!({"name":"_demo_icon_","id":eid}).to_string();
        for (path, body) in [
            ("name/_demo_icon_".into(), desc.as_bytes()),
            (format!("{eid}/image"), img.get_ref().as_slice()),
        ] {
            let mut s = loop {
                if let Ok((s, _)) = listener.accept() {
                    break s;
                }
                assert!(start.elapsed().as_secs() < 5);
                std::thread::sleep(Duration::from_millis(5));
            };
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut line = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(&s), &mut line).unwrap();
            assert!(line.starts_with(&format!("GET /api/v4/emoji/{path} HTTP/")));
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            s.write_all(body).unwrap();
        }
    });
    let result = rt.block_on(load_media(
        &api,
        &MediaKey::Named("_demo_icon_".into()),
        false,
    ));
    server.join().unwrap();
    assert_eq!(result.unwrap()[0].0.size, [44, 23]);
}
