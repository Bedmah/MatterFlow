//! An ephemeral, account-bound image index. Network and decoding never run on the UI thread.
use super::*;
use matterflow::api::PAGE;
use std::{collections::HashSet, sync::Arc, time::Instant};
use tokio::{sync::mpsc, task::JoinHandle};

#[derive(Clone)]
struct Photo {
    file: FileInfo,
    post: String,
    author: String,
    at: i64,
    order: usize,
}
type Cursor = (String, i64);
fn collect(posts: &[Post], channel: &str, root: Option<&str>) -> (Vec<Photo>, Option<Cursor>) {
    let mut list = Vec::new();
    let mut cursor: Option<Cursor> = None;
    for p in posts.iter().filter(|p| {
        p.channel_id == channel
            && p.delete_at == 0
            && root.is_none_or(|r| p.id == r || p.root_id == r)
    }) {
        if root != Some(&p.id)
            && cursor
                .as_ref()
                .is_none_or(|(id, at)| (p.create_at, &p.id) < (*at, id))
        {
            cursor = Some((p.id.clone(), p.create_at))
        }
        for (order, f) in p.files().iter().enumerate().filter(|(_, f)| f.picture()) {
            list.push(Photo {
                file: f.clone(),
                post: p.id.clone(),
                author: p.user_id.clone(),
                at: p.create_at,
                order,
            })
        }
    }
    list.sort_by(|a, b| (a.at, &a.post, a.order).cmp(&(b.at, &b.post, b.order)));
    (list, cursor)
}
type FrameData = (Arc<ColorImage>, Duration);
struct FrameSet {
    frames: Vec<FrameData>,
    index: usize,
    deadline: Instant,
    textures: Vec<(Rect, TextureHandle)>,
}
impl FrameSet {
    fn current(&self) -> &Arc<ColorImage> {
        &self.frames[self.index].0
    }
    fn sync(&mut self, ctx: &Context, paused: bool) {
        let now = Instant::now();
        if self.frames.len() > 1 && !paused && media::visible_viewport(ctx) {
            if self.deadline <= now {
                self.index = (self.index + 1) % self.frames.len();
                self.deadline = now + self.frames[self.index].1;
                // GIF frames share their canvas. Keep the texture when it fits in one tile.
                let next = &self.frames[self.index].0;
                if let [(_, texture)] = self.textures.as_mut_slice()
                    && texture.size() == next.size
                {
                    texture.set_partial([0, 0], ImageData::Color(next.clone()), TextureOptions::LINEAR);
                } else {
                    self.textures.clear();
                }
            }
            ctx.request_repaint_after(self.deadline.saturating_duration_since(now));
        }
        if !self.textures.is_empty() {
            return;
        }
        let img = self.current().clone();
        let [w, h] = img.size;
        let max = ctx.input(|i| i.max_texture_side).max(1);
        for y in (0..h).step_by(max) {
            for x in (0..w).step_by(max) {
                let r = place(
                    x as f32,
                    y as f32,
                    (w - x).min(max) as f32,
                    (h - y).min(max) as f32,
                );
                let part = if w <= max && h <= max {
                    img.clone()
                } else {
                    Arc::new(img.region(&r, None))
                };
                self.textures.push((
                    r,
                    ctx.load_texture("Photo", ImageData::Color(part), TextureOptions::LINEAR),
                ));
            }
        }
    }
}
use matterflow::jira::{Attachment as JiraFile, Config as JiraConfig,ClientV2,Secret};
struct Gallery{
    cfg:JiraConfig,files:Vec<JiraFile>,thumbs:std::collections::HashMap<String,TextureHandle>,
    raw:Option<Arc<Vec<u8>>>,notice:Option<(Instant,String)>,saving:bool,
}
enum Packet {
    Original(String,Arc<Vec<u8>>),
    Saved(Option<bool>),
    Image(String, Option<Vec<FrameData>>),
    Page(Option<(Vec<Photo>, Option<Cursor>, bool)>),
    Warm(String, Vec<u8>),
}
pub(super) struct Viewer {
    jira:Option<Gallery>,
    epoch: (u64, u64),
    channel: String,
    root: Option<String>,
    cursor: Option<Cursor>,
    auto: bool,
    more: bool,
    page_error: bool,
    copy_error: Option<Instant>,
    entries: Vec<Photo>,
    at: usize,
    job: Option<JoinHandle<()>>,
    page: Option<JoinHandle<()>>,
    preload: Vec<JoinHandle<()>>,
    warm: Vec<(String, Vec<u8>)>,
    tx: mpsc::Sender<Packet>,
    rx: mpsc::Receiver<Packet>,
    picture: Option<FrameSet>,
    failed: bool,
    zoom: f32,
    pan: Vec2,
    turn: u8,
    paused: bool,
    detached: bool,
    pub(super) full: bool,
    focus: Option<Id>,
    idle: Instant,
    wheel: Option<Instant>,
    since: Instant,
    closing: Option<Instant>,
    jump: bool,
    lane: Option<ViewerLane>,
}
impl Drop for Viewer {
    fn drop(&mut self) {
        for h in self
            .preload
            .drain(..)
            .chain(self.job.take())
            .chain(self.page.take())
        {
            h.abort()
        }
    }
}
fn rotate(v: Vec2, n: u8) -> Vec2 {
    match n % 4 {
        1 => vec2(-v.y, v.x),
        2 => -v,
        3 => vec2(v.y, -v.x),
        _ => v,
    }
}
fn fit_scale(canvas: Vec2, rotated: Vec2, px: f32) -> f32 {
    (canvas.x / rotated.x)
        .min(canvas.y / rotated.y)
        .min(4. / px)
        .max(0.0001)
}
fn zoom_at(pan: Vec2, point: Vec2, ratio: f32) -> Vec2 {
    point - (point - pan) * ratio
}
fn limited(pan: Vec2, size: Vec2, area: Vec2) -> Vec2 {
    let limit = ((size - area) * 0.5).max(Vec2::ZERO);
    pan.max(-limit).min(limit)
}
use crate::controller::ViewerLane;
fn lane_posts(c:&crate::controller::Chat, lane:ViewerLane)->Option<(&str,&[Post])>{
    match lane {
        ViewerLane::Peek(token)=>{
            let peek=c.peek.as_ref()?;
            (peek.token==token && peek.session==c.drag_nonce && c.side_candidate(&peek.id)).then_some((&peek.id,&peek.posts))
        }
        ViewerLane::Pinned(token)=>{
            let id=&c.split.id;
            if c.split.token!=token || !c.pinned(id) {return None}
            Some((id,&c.extra.cache.get(id)?.posts))
        }
    }
}
impl Viewer {
    fn open(s: &Controller, ctx: &Context) -> Option<Self> {
        let c = &s.chat;
        let (files, i, _) = c.extra.viewer.as_ref()?;
        // An empty gallery is reserved for the currently open profile.
        if files.is_empty() {
            let Panel::Profile(uid)=&c.panel else{return None};
            let u=c.users.get(uid)?;
            let photo=Photo{file:FileInfo{name:u.title(),..Default::default()},post:String::new(),
                author:u.id.clone(),at:u.last_picture_update,order:0};
            return Self::create(s,ctx,vec![photo],0,None,None,None)
        }
        let id = &files.get(*i)?.id;
        if let Some(lane)=c.extra.viewer_lane {
            let (channel,posts)=lane_posts(c,lane)?;
            let (mut entries,_) = collect(posts,channel,None);
            entries.retain(|v|!c.removals.contains(&v.post) && posts.iter().any(|p|p.id==v.post && !super::peek::private_post(p)));
            let at=entries.iter().position(|v|v.file.id==*id)?;
            let mut view=Self::create(s,ctx,entries,at,None,None,None)?;
            view.lane=Some(lane);
            view.more=false;
            return Some(view)
        }
        let root = match &c.panel {
            Panel::Thread(r) if c.extra.viewer_thread => Some(r.clone()),
            _ => None,
        };
        let posts = if root.is_some() {
            &c.results
        } else {
            &c.feed.posts
        };
        let (mut entries, cursor) = collect(posts, &c.current, root.as_deref());
        if root.is_none()
            && let Panel::Thread(_) = c.panel
        {
            let (extra, _) = collect(&c.results, &c.current, None);
            entries.extend(extra);
            entries.sort_by(|a, b| (a.at, &a.post, a.order).cmp(&(b.at, &b.post, b.order)));
            let mut known = HashSet::new();
            entries.retain(|p| known.insert(p.file.id.clone()));
        }
        let at = entries.iter().position(|v| v.file.id == *id)?;
        Self::create(s,ctx,entries,at,root,cursor,None)
    }
    pub(super) fn jira(s:&Controller,ctx:&Context,cfg:JiraConfig,files:&[JiraFile],id:&str,thumbs:std::collections::HashMap<String,TextureHandle>)->Option<Self>{
        let files=files.iter().filter(|f|f.image&&!f.url.is_empty()).cloned().collect::<Vec<_>>();
        let at=files.iter().position(|f|f.id==id)?;
        let entries=files.iter().enumerate().map(|(order,f)|Photo{file:FileInfo{id:f.id.clone(),name:f.name.clone(),size:f.size as i64,..Default::default()},post:String::new(),author:String::new(),at:0,order}).collect();
        Self::create(s,ctx,entries,at,None,None,Some(Gallery{cfg,files,thumbs,raw:None,notice:None,saving:false}))
    }
    fn create(s:&Controller,ctx:&Context,entries:Vec<Photo>,at:usize,root:Option<String>,cursor:Option<Cursor>,jira:Option<Gallery>)->Option<Self>{
        let c=&s.chat;
        let (tx, rx) = mpsc::channel(5);
        let now = Instant::now();
        let focus = ctx.memory(|m| m.focused());
        if let Some(id) = focus {
            ctx.memory_mut(|m| m.surrender_focus(id))
        }
        let mut v = Self {
            epoch: (s.serial_session, c.extra.generation),
            channel: c.current.clone(),
            root,
            cursor,
            auto: true,
            more: jira.is_none() && !entries[at].file.id.is_empty(),jira,
            page_error: false,
            copy_error: None,
            entries,
            at,
            tx,
            rx,
            job: None,
            page: None,
            preload: vec![],
            warm: vec![],
            picture: None,
            failed: false,
            zoom: 1.,
            pan: Vec2::ZERO,
            turn: 0,
            paused: false,
            detached: false,
            full: false,
            focus,
            idle: now,
            wheel: None,
            since: now,
            closing: None,
            jump: false,
            lane: None,
        };
        v.load(ctx, s);
        Some(v)
    }
    fn load(&mut self, ctx: &Context, s: &Controller) {
        self.auto = true;
        self.zoom = 1.;
        self.pan = Vec2::ZERO;
        self.turn = 0;
        self.picture = None;
        self.failed = false;
        self.paused = false;
        for j in self.preload.drain(..).chain(self.job.take()) {
            j.abort()
        }
        let api=s.api.clone();
        let jira=self.jira.as_mut().map(|j|{j.raw=None;(j.cfg.clone(),j.files[self.at].clone())});
        let tx = self.tx.clone();
        let ui = ctx.clone();
        let id = self.entries[self.at].file.id.clone();
        let portrait=(id.is_empty() && jira.is_none()).then(||MediaKey::Avatar(self.entries[self.at].author.clone(),self.entries[self.at].at));
        let data = self
            .warm
            .iter()
            .position(|(key, _)| *key == id)
            .map(|pos| self.warm.swap_remove(pos).1);
        self.warm.clear();
        self.job = Some(s.rt.spawn(async move {
            let key = MediaKey::Full(id.clone());
            let data = match data {
                Some(bytes) => Some(Arc::new(bytes)),
                None => if let Some((cfg, f)) = jira {
                    match Secret::load(&cfg).and_then(|sec| ClientV2::new(&cfg, &sec)) {
                        Ok(client) => client.original(&f).await.ok().map(Arc::new).inspect(|bytes| {
                            let _ = tx.try_send(Packet::Original(id.clone(), bytes.clone()));
                        }),
                        Err(_) => None,
                    }
                } else if let Some(api) = api {
                    api.media(portrait.as_ref().unwrap_or(&key)).await.ok().map(Arc::new)
                } else { None },
            };
            static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
            let permit = ONE.acquire().await.ok();
            let img = tokio::task::spawn_blocking(move || {
                let _held = permit;
                Some(
                    media::decode(&key, data.as_deref()?)?
                        .into_iter()
                        .map(|(im, d)| (Arc::new(im), d))
                        .collect::<Vec<_>>(),
                )
            })
            .await
            .ok()
            .flatten()
            .filter(|v| !v.is_empty());
            let _ = tx.send(Packet::Image(id, img)).await;
            ui.request_repaint();
        }));
    }
    fn earlier(&mut self, s: &Controller, ctx: &Context) {
        if self.page.is_some() || !self.more {
            return;
        }
        let (Some(api), Some((id, time))) = (s.api.clone(), self.cursor.clone()) else {
            self.more = false;
            return;
        };
        self.page_error = false;
        let channel = self.channel.clone();
        let root = self.root.clone();
        let tx = self.tx.clone();
        let ui = ctx.clone();
        self.page = Some(s.rt.spawn(async move {
            let answer = if let Some(r) = &root {
                api.thread_page(r, Some((&id, time))).await
            } else {
                api.history(&channel, Some(&id)).await
            };
            let page = answer.ok().map(|posts| {
                let (items, cursor) = collect(&posts, &channel, root.as_deref());
                let more =
                    posts.len() >= PAGE && cursor.as_ref().is_some_and(|(next, _)| *next != id);
                (items, cursor, more)
            });
            let _ = tx.send(Packet::Page(page)).await;
            ui.request_repaint()
        }));
    }
    fn poll(&mut self, s: &Controller, ctx: &Context) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Packet::Original(id,data) if self.entries[self.at].file.id==id=>{if let Some(j)=&mut self.jira{j.raw=Some(data)}}
                Packet::Saved(ok)=>if let Some(j)=&mut self.jira{
                    j.saving=false;
                    j.notice=ok.map(|ok|(Instant::now(),if ok{"Оригинал сохранён"}else{"Не удалось сохранить. Выберите новое имя файла"}.into()))
                },
                Packet::Image(id, frames) if id == self.entries[self.at].file.id => {
                    self.job = None;
                    self.failed = frames.is_none();
                    self.picture = frames.map(|frames| FrameSet {
                        index: 0,
                        deadline: Instant::now() + frames[0].1,
                        frames,
                        textures: vec![],
                    });
                    if !self.failed && self.jira.is_none() && self.lane.is_none() {
                        for index in [self.at.wrapping_sub(1), self.at + 1] {
                            let Some(f) = self.entries.get(index).map(|e| &e.file) else {
                                continue;
                            };
                            if !(1..=8 * 1024 * 1024).contains(&f.size) {
                                continue;
                            }
                            let Some(api) = s.api.clone() else { continue };
                            let tx = self.tx.clone();
                            let key = f.id.clone();
                            self.preload.push(s.rt.spawn(async move {
                                if let Ok(bytes) = api.media(&MediaKey::Full(key.clone())).await
                                    && bytes.len() <= 8 << 20
                                {
                                    let _ = tx.send(Packet::Warm(key, bytes)).await;
                                }
                            }));
                        }
                    }
                }
                Packet::Warm(key, b) if self.warm.len() < 2 => self.warm.push((key, b)),
                Packet::Page(page) => {
                    self.page = None;
                    self.page_error = page.is_none();
                    if let Some((mut photos, cursor, more)) = page {
                        photos.retain(|p| !s.chat.removals.contains(&p.post));
                        let active = self.entries[self.at].file.id.clone();
                        let mut ids = HashSet::new();
                        photos.append(&mut self.entries);
                        photos.sort_by(|a, b| {
                            (a.at, &a.post, a.order).cmp(&(b.at, &b.post, b.order))
                        });
                        photos.retain(|p| ids.insert(p.file.id.clone()));
                        self.at = photos
                            .iter()
                            .position(|v| v.file.id == active)
                            .unwrap_or_default();
                        self.entries = photos;
                        self.cursor = cursor;
                        self.more = more;
                    }
                }
                _ => {}
            }
        }
        if self.auto && self.at < 3 && self.more && !self.page_error && self.entries.len() < 2000 {
            self.auto = false;
            self.earlier(s, ctx)
        }
    }

    fn shade(&self, ctx: &Context) -> f32 {
        if ctx.style().animation_time <= 0. {
            return if self.closing.is_some() { 0. } else { 1. };
        }
        let time = self
            .closing
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(self.since)
            .as_secs_f32();
        let entering = 1. - (1. - time / 0.14).clamp(0., 1.).powi(3);
        entering
            * self.closing.map_or(1., |v| {
                (1. - v.elapsed().as_secs_f32() / 0.12).max(0.).powi(2)
            })
    }

    pub(super) fn jira_frame(&mut self,ctx:&Context,s:&mut Controller,m:&mut media::Media,l:Lang,wheel:bool)->bool{
        self.poll(s,ctx);
        Modal::new(Id::new("jira-photo")).backdrop_color(Color32::from_black_alpha(240)).frame(Frame::NONE).show(ctx,|ui|{
            let size=ctx.content_rect().size();ui.set_max_size(size);ui.set_min_size(size);self.show(ui,s,m,l,wheel)
        });
        if self.closing.is_some_and(|t|ctx.style().animation_time<=0.||t.elapsed()>=Duration::from_millis(120)){
            if let Some(id)=self.focus{ctx.memory_mut(|m|m.request_focus(id))}
            return false
        }
        true
    }
    fn show(
        &mut self,
        ui: &mut Ui,
        s: &mut Controller,
        m: &mut media::Media,
        l: Lang,
        wheel_zoom: bool,
    ) {
        let ctx = ui.ctx().clone();
        let t = |a, b| l.t(a, b);
        let rect = ui.max_rect();
        let canvas = rect.shrink2(vec2(12., 68.));
        let now = Instant::now();
        let r = ui.interact(rect, ui.id().with("stage"), Sense::click_and_drag());
        let mut step = 0isize;

        let mut reveal = false;
        let mut save = false;
        let mut copy = false;
        let mut reset = false;
        let mut close = false;
        let mut fullscreen = false;
        let mut rotate_it = false;
        let mut factor = 1.;
        let mut wheel = 0.;
        let mut detach = false;
        let mut moved = false;
        let popup = Popup::is_any_open(&ctx);
        ctx.input_mut(|i| {
            if i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed() || !i.events.is_empty() {
                moved = true
            }
            if !popup && i.consume_key(Modifiers::NONE, Key::Escape) {
                if self.full {
                    fullscreen = true
                } else {
                    close = true
                }
            }
            fullscreen |= i.consume_key(Modifiers::NONE, Key::F11);
            copy = i.consume_key(Modifiers::CTRL, Key::C) || i.events.contains(&Event::Copy);
            save = i.consume_key(Modifiers::CTRL, Key::S);
            reset = i.consume_key(Modifiers::CTRL, Key::Num0);
            if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                step = 1
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                step = -1
            }
            for ev in &i.events {
                match ev {
                    Event::MouseWheel {
                        delta,
                        modifiers,
                        unit,
                    } => {
                        let d = delta.y
                            * if *unit == MouseWheelUnit::Point {
                                1.
                            } else {
                                36.
                            };
                        if wheel_zoom || modifiers.ctrl || modifiers.command {
                            factor *= (d * 0.004).clamp(-1., 1.).exp()
                        } else {
                            wheel += d;
                        }
                    }
                    Event::Zoom(z) => factor *= *z,
                    _ => {}
                }
            }
            i.events.retain(|e| {
                !matches!(
                    e,
                    Event::MouseWheel { .. }
                        | Event::Zoom(_)
                        | Event::Copy
                        | Event::Paste(_)
                        | Event::Text(_)
                        | Event::Cut
                )
            });
            i.raw_scroll_delta = Vec2::ZERO;
            i.smooth_scroll_delta = Vec2::ZERO;
        });
        if moved {
            self.idle = now
        }
        let opacity = self.shade(&ctx);
        if opacity < 1. {
            ctx.request_repaint()
        }
        ui.set_opacity(opacity);
        let pointer = ctx.pointer_hover_pos().unwrap_or(canvas.center());
        let hud = self.idle.elapsed() < Duration::from_secs(3)
            || Popup::is_any_open(&ctx)
            || !canvas.contains(pointer);
        if hud && self.idle.elapsed() < Duration::from_secs(3) {
            ctx.request_repaint_after(Duration::from_millis(450))
        }
        let current = self.entries[self.at].clone();
        let f = &current.file;
        let portrait=f.id.is_empty() && self.jira.is_none();
        let count = self.entries.len();
        let px = ctx.pixels_per_point();
        let mut fit = 1.;
        let mut size = Vec2::ZERO;
        if let Some(pic) = &mut self.picture {
            pic.sync(&ctx, self.paused);
            let [w, h] = pic.current().size;
            size = vec2(w as f32, h as f32);
            let rotated = rotate(size, self.turn).abs();
            fit = fit_scale(canvas.size(), rotated, px);
            if r.double_clicked() && canvas.contains(pointer) {
                if (self.zoom - 1.).abs() < 0.001 {
                    factor = 1. / (fit * px)
                } else {
                    reset = true
                }
            }
            if r.dragged_by(PointerButton::Primary) {
                self.pan += r.drag_delta()
            }
            if wheel.abs() > 0.
                && self.zoom <= 1.001
                && self
                    .wheel
                    .is_none_or(|v| v.elapsed() > Duration::from_millis(205))
            {
                step = if wheel < 0. { 1 } else { -1 };
                self.wheel = Some(now)
            } else if self.zoom > 1.001 {
                self.pan.y += wheel
            }
        }
        if self.zoom > 1. {
            r.clone().on_hover_cursor(if r.dragged() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
        }
        let painter = ui.painter().with_clip_rect(canvas);
        if let Some(pic) = &self.picture {
            let scale = fit * self.zoom;
            self.pan = limited(
                self.pan,
                rotate(size, self.turn).abs() * scale,
                canvas.size(),
            );
            let center = canvas.center() + self.pan;
            let image = Rect::from_center_size(center, rotate(size, self.turn).abs() * scale);
            if !portrait && self.jira.is_none() && !popup && self.zoom <= 1.
                && super::transfer::begins(&r, image)
                && ctx.input(|i| i.pointer.press_origin().is_some_and(|p| image.contains(p) && canvas.contains(p)))
            {
                if let Some(lane) = self.lane {
                    // A preview or pinned gallery may belong to a different
                    // channel than the current one. Never fall back to it.
                    if let Some((source, _)) = lane_posts(&s.chat, lane) {
                        let source = source.to_owned();
                        let mut file = f.clone();
                        if file.post_id.is_empty() {
                            file.post_id = current.post.clone();
                        }
                        super::relay::begin_from(s, vec![file], &ctx, source);
                    }
                } else {
                    super::relay::begin(s, vec![f.clone()], &ctx);
                }
            }
            if !popup && r.clicked_by(PointerButton::Primary) && !image.contains(pointer) {
                close = true;
                if self.full {
                    self.closing = Some(now);
                }
            }
            for (tile, tx) in &pic.textures {
                let mut mesh = Mesh::with_texture(tx.id());
                mesh.add_rect_with_uv(
                    *tile,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
                for v in &mut mesh.vertices {
                    v.pos = center + rotate(v.pos.to_vec2() - size * 0.5, self.turn) * scale
                }
                painter.add(Shape::mesh(mesh));
            }
        } else if self.failed {
            let fail = Rect::from_center_size(canvas.center(), vec2(canvas.width().min(345.), 70.));
            ui.scope_builder(UiBuilder::new().max_rect(fail), |ui| {
                ui.vertical_centered(|ui| {
                    ui.colored_label(
                        Color32::WHITE,
                        t("Не удалось открыть оригинал", "Unable to open original"),
                    );
                    if ui.button(t("Повторить", "Retry")).clicked() {
                        self.load(&ctx, s)
                    }
                });
            });
        } else {
            ui.put(
                Rect::from_center_size(canvas.center(), Vec2::splat(30.)),
                Spinner::new(),
            );
        }
        let jira=self.jira.is_some();
        let saved = !portrait && !jira && s.chat.downloads.get(&f.id).is_some();
        let mut menu = |ui: &mut Ui| {
            if saved && ui.button(t("Открыть папку", "Show in folder")).clicked() {
                reveal = true;
                ui.close()
            }
            for (item, action) in [
                (t("Копировать изображение", "Copy image"), &mut copy),
                (t("Сохранить оригинал…", "Save original…"), &mut save),
                (t("Повернуть на 90°", "Rotate 90°"), &mut rotate_it),
                (t("К сообщению", "Go to message"), &mut self.jump),
                (
                    t("Во весь экран · F11", "Full screen · F11"),
                    &mut fullscreen,
                ),
                (
                    if self.detached {
                        t("Вернуть", "Merge")
                    } else {
                        t("Отдельное окно", "Separate window")
                    },
                    &mut detach,
                ),
            ] {
                if portrait && (item==t("К сообщению","Go to message") || item==t("Сохранить оригинал…","Save original…")){continue}
                if (jira || self.lane.is_some()) && (item==t("К сообщению","Go to message")||item==t("Отдельное окно","Separate window")){continue}
                if ui.button(item).clicked() {
                    *action = true;
                    ui.close()
                }
            }
        };
        r.clone().context_menu(|ui| {
            kit::above_modal(r.layer_id, ui);
            menu(ui);
        });
        if hud {
            let top = place(rect.left() + 12., rect.top() + 8., rect.width() - 24., 50.);
            let controls = if top.width() > 620. {
                if saved { 336. } else { 304. }
            } else {
                105.
            };
            let room = (top.width() - controls - 12.).max(40.);
            let meta = if portrait {format!("{}×{}",size.x as u32,size.y as u32)} else if jira {
                let mut meta=format!("Jira  ·  {}×{}",size.x as u32,size.y as u32);
                let bytes=self.jira.as_ref().and_then(|j|j.raw.as_ref()).map_or(f.size.max(0) as usize,|bytes|bytes.len());
                if bytes>0{meta.push_str(&format!("  ·  {}",feed::byte_size(bytes as u64,l)))}
                meta
            }else{format!(
                "{}  ·  {}  ·  {} {}  ·  {}×{}  ·  {}",
                if saved {
                    t("Скачано", "Downloaded")
                } else {
                    t("Не скачано", "Not downloaded")
                },
                s.chat.name(&current.author),
                chats::stamp(current.at, true),
                chats::stamp(current.at, false),
                size.x as u32,
                size.y as u32,
                feed::byte_size(f.size.max(0) as u64, l)
            )};
            truncated(
                ui,
                top.left_top() + vec2(0., 11.),
                &f.name,
                semibold(15.),
                Color32::WHITE,
                room,
            );
            truncated(
                ui,
                top.left_top() + vec2(0., 33.),
                &meta,
                font(12.),
                Color32::LIGHT_GRAY,
                room,
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(place(top.right() - controls, top.top(), controls, 44.))
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing = vec2(3., 2.);
                    let tool = |ui: &mut Ui, name: &str, hint: &str, side: f32| {
                        let response = icons::tool(ui, name, hint, side);
                        if !response.hovered() && !response.has_focus() {
                            mark(
                                ui,
                                response.rect.center(),
                                name,
                                18.,
                                Color32::from_rgb(207, 222, 239),
                            );
                        }
                        response
                    };
                    close |= tool(ui, "x", t("Закрыть · Esc", "Close · Esc"), 31.).clicked();
                    let more = tool(ui, "ellipsis", t("Действия", "Actions"), 29.);
                    Popup::menu(&more).show(|ui| {
                        kit::above_modal(more.layer_id, ui);
                        if self.lane.is_none() && !portrait && !jira && ui.button(t("К сообщению", "Go to message")).clicked() {
                            self.jump = true;
                            ui.close()
                        }
                        if ui.button(t("Повернуть", "Rotate")).clicked() {
                            rotate_it = true;
                            ui.close()
                        }
                        if self.lane.is_none() && !jira && ui
                            .button(t("Отделить / вернуть", "Detach / merge"))
                            .clicked()
                        {
                            detach = true;
                            ui.close()
                        }
                        if ui.button(t("Скопировать", "Copy")).clicked() {
                            copy = true;
                            ui.close()
                        }
                        if saved && ui.button(t("Открыть папку", "Show in folder")).clicked()
                        {
                            reveal = true;
                            ui.close()
                        }
                        if !portrait && ui.button(t("Сохранить…", "Save…")).clicked() {
                            save = true;
                            ui.close()
                        }
                    });
                    fullscreen |= tool(ui, "panels-top-left", "F11", 29.).clicked();
                    if controls > 200. {
                        if saved {
                            reveal |=
                                tool(ui, "folder-open", t("Открыть папку", "Show in folder"), 29.)
                                    .clicked()
                        }
                        if !portrait {save |= tool(ui, "arrow-down", "Ctrl+S", 29.).clicked();}
                        copy |= tool(ui, "copy", "Ctrl+C", 29.).clicked();
                        if ui.button("+").clicked() {
                            factor = 1.25
                        }
                        if ui
                            .button(format!("{:.0}%", 100. * self.zoom * fit * px))
                            .on_hover_text("Ctrl+0")
                            .clicked()
                        {
                            reset = true
                        }
                        if ui.button("−").clicked() {
                            factor = 0.8
                        }
                    }
                },
            );
            for (prev, on) in [
                (true, self.at > 0 || self.more),
                (false, self.at + 1 < count),
            ] {
                let point = pos2(
                    if prev {
                        rect.left() + 29.
                    } else {
                        rect.right() - 29.
                    },
                    rect.center().y,
                );
                if on
                    && ((pointer.x - point.x).abs() < 110.
                        || self.idle.elapsed() < Duration::from_millis(900))
                {
                    let b = ui.interact(
                        Rect::from_center_size(point, Vec2::splat(44.)),
                        ui.id().with(prev),
                        Sense::click(),
                    );
                    ui.painter().circle_filled(
                        point,
                        21.,
                        if b.hovered() {
                            acc_color()
                        } else {
                            Color32::from_black_alpha(155)
                        },
                    );
                    mark(
                        ui,
                        point,
                        if prev {
                            "chevron-left"
                        } else {
                            "chevron-right"
                        },
                        25.,
                        Color32::WHITE,
                    );
                    if b.clicked() {
                        step = if prev { -1 } else { 1 }
                    }
                }
            }
            let y = rect.bottom() - 35.;
            let label = format!(
                "{} {} {}{}",
                self.at + 1,
                t("из", "of"),
                count,
                if self.more { " +" } else { "" }
            );
            let status = ui.put(
                place(rect.left() + 9., y - 17., 102., 34.),
                Button::new(label),
            );
            if status
                .on_hover_text(t(
                    "Из загруженных · искать раньше",
                    "Loaded · search earlier",
                ))
                .clicked()
                && self.more
            {
                self.earlier(s, &ctx)
            }
            let shown = count.min((((rect.width() - 235.) / 47.) as usize).clamp(1, 13));
            let start = self.at.saturating_sub(shown / 2).min(count - shown);
            for j in 0..if portrait {0}else{shown} {
                let k = start + j;
                let box_ = Rect::from_center_size(
                    pos2(
                        rect.center().x + (j as f32 - (shown - 1) as f32 / 2.) * 47.,
                        y,
                    ),
                    Vec2::splat(41.),
                );
                let b = ui.interact(box_, ui.id().with(("thumb", k)), Sense::click());
                ui.painter().rect_filled(box_, 6, Color32::from_gray(44));
                if let Some((id, d)) =
                    if let Some(j)=&self.jira{j.thumbs.get(&self.entries[k].file.id).map(|tex|(tex.id(),tex.size_vec2()))}else{m.picture(&ctx,&MediaKey::Thumbnail(self.entries[k].file.id.clone()),&self.entries[k].file)}
                {
                    let part = d.min_elem();
                    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(part / d.x, part / d.y));
                    Image::new((id, box_.size()))
                        .uv(uv)
                        .corner_radius(6)
                        .paint_at(ui, box_)
                }
                if b.clicked() {
                    step = k as isize - self.at as isize
                }
                if k == self.at || b.hovered() {
                    ui.painter().rect_stroke(
                        box_.expand(1.),
                        7,
                        Stroke::new(
                            2_f32,
                            if k == self.at {
                                acc_color()
                            } else {
                                Color32::WHITE
                            },
                        ),
                        StrokeKind::Outside,
                    );
                }
            }
            if self.picture.as_ref().is_some_and(|p| p.frames.len() > 1) {
                if ui
                    .put(
                        place(rect.right() - 102., y - 16., 92., 32.),
                        Button::new(if self.paused {
                            t("Играть", "Play")
                        } else {
                            t("Пауза", "Pause")
                        }),
                    )
                    .clicked()
                {
                    self.paused = !self.paused
                }
            } else if self.page_error {
                if ui
                    .put(
                        place(rect.right() - 108., y - 16., 99., 32.),
                        Button::new(t("Повторить", "Retry")),
                    )
                    .clicked()
                {
                    self.earlier(s, &ctx)
                }
            } else if self.page.is_some() {
                ui.put(place(rect.right() - 66., y - 14., 28., 28.), Spinner::new());
            } else if controls < 200. {
                ui.painter().text(
                    pos2(rect.right() - 16., y),
                    Align2::RIGHT_CENTER,
                    format!("{:.0}%", 100. * self.zoom * fit * px),
                    font(13.),
                    Color32::WHITE,
                );
            }
        }
        if reveal {
            s.reveal(&f.id)
        }
        if let Some(j)=&mut self.jira{
            if save && !j.saving && self.picture.is_some() && let Some(data)=j.raw.clone(){
                j.saving=true;
                let tx=self.tx.clone();let ui=ctx.clone();let name=matterflow::files::safe_name(&f.name);
                s.rt.spawn_blocking(move||{
                    let ok=rfd::FileDialog::new().set_file_name(name).save_file().map(|p|matterflow::files::save(&p,&data).is_ok());
                    let _=tx.blocking_send(Packet::Saved(ok));ui.request_repaint()
                });
            }
            if let Some((time,text))=&j.notice && time.elapsed()<Duration::from_secs(3){
                ui.painter().text(canvas.center_top()+vec2(0.,24.),Align2::CENTER_CENTER,text,font(16.),Color32::WHITE);
                ctx.request_repaint_after(Duration::from_secs(3).saturating_sub(time.elapsed()));
            }
        }else if save && !portrait{s.download(f.clone())}
        if copy && let Some(pic) = &self.picture {
            if wayland::active() {
                self.copy_error = (!wayland::copy_image(pic.current())).then_some(now);
            } else {
                ctx.copy_image((**pic.current()).clone());
            }
        }
        if let Some(at) = self.copy_error && at.elapsed() < Duration::from_secs(3) {
            ui.painter().text(
                canvas.center_top() + vec2(0., 24.),
                Align2::CENTER_CENTER,
                t("Не удалось скопировать изображение", "Could not copy image"),
                font(16.), Color32::WHITE,
            );
            ctx.request_repaint_after(Duration::from_secs(3).saturating_sub(at.elapsed()));
        }
        if rotate_it {
            self.turn = (self.turn + 1) % 4;
            reset = true
        }
        if reset {
            self.zoom = 1.;
            self.pan = Vec2::ZERO
        }
        if factor != 1. {
            let next = (self.zoom * factor).clamp(0.1, 128.);
            self.pan = zoom_at(
                self.pan,
                if canvas.contains(pointer) {
                    pointer - canvas.center()
                } else {
                    Vec2::ZERO
                },
                next / self.zoom,
            );
            self.zoom = next
        }
        if step != 0 {
            let next = self.at.saturating_add_signed(step).min(count - 1);
            if next != self.at {
                self.at = next;
                self.load(&ctx, s)
            } else if step < 0 {
                self.earlier(s, &ctx)
            }
        }
        if portrait||self.lane.is_some(){self.jump=false;detach=false;}
        if close || self.jump || detach {
            if self.full {
                fullscreen = true
            } else if detach {
                self.detached = !self.detached
            } else {
                self.closing = Some(now)
            }
        }
        if fullscreen {
            self.full = !self.full;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.full))
        }
        if factor != 1. || reset || step != 0 || close || self.closing.is_some() || detach {
            ctx.request_repaint()
        }
    }
}

impl App {
    pub(super) fn photos(&mut self, ctx: &Context) {
        let s = &mut self.state;
        if s.chat.extra.viewer.is_none() {
            self.viewer = None;
            return;
        }
        if self.viewer.is_none() {
            self.viewer = Viewer::open(s, ctx)
        }
        let Some(v) = self.viewer.as_mut() else {
            s.chat.extra.viewer = None;
            return;
        };
        let m = &mut self.media;
        let lang = self.lang;
        // A deletion invalidates cached media everywhere. Keep a still-authorized
        // picture open, prune removed neighbours and track it by file identity.
        if v.epoch.0 == s.serial_session && v.epoch.1 != s.chat.extra.generation {
            let selected = &v.entries[v.at];
            if selected.post.is_empty() || !s.chat.removals.contains(&selected.post) {
                let active = selected.file.id.clone();
                v.entries.retain(|p| p.post.is_empty() || !s.chat.removals.contains(&p.post));
                v.at = v.entries.iter().position(|p| p.file.id == active).unwrap_or_default();
                v.warm.clear();
                v.epoch.1 = s.chat.extra.generation;
            }
        }
        if v.epoch != (s.serial_session, s.chat.extra.generation)
            || v.channel != s.chat.current
            || v.lane.is_some_and(|lane|lane_posts(&s.chat,lane).is_none_or(|(_,posts)|{
                let selected=&v.entries[v.at];
                s.chat.removals.contains(&selected.post)||!posts.iter().any(|p|
                    p.id==selected.post && p.delete_at==0 && !super::peek::private_post(p) &&
                    p.files().iter().any(|f| f.id==selected.file.id))
            }))
            || s.api.is_none()
        {
            if v.full && !v.detached {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false))
            }
            self.viewer = None;
            s.chat.extra.viewer = None;
            return;
        }
        v.poll(s, ctx);
        if v.detached {
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("photo-window"),
                ViewportBuilder::default()
                    .with_title("MatterFlow")
                    .with_inner_size(vec2(940., 700.).min(geometry::available(ctx)))
                    .with_min_inner_size(vec2(390., 300.).min(geometry::available(ctx))),
                |sub, _| {
                    if sub.input(|i| i.viewport().close_requested()) {
                        v.detached = false;
                        v.full = false;
                        ctx.request_repaint();
                        return;
                    }
                    geometry::constrain(sub, vec2(390., 300.), false);
                    CentralPanel::default()
                        .frame(Frame::NONE.fill(Color32::from_gray(14)))
                        .show(sub, |ui| v.show(ui, s, m, lang, self.dock.cfg.wheel_zoom));
                },
            );
        } else {
            let shade = v.shade(ctx);
            Modal::new(Id::new("photo"))
                .backdrop_color(Color32::from_black_alpha((235. * shade) as u8))
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    let area = ctx.content_rect().size();
                    ui.set_max_size(area);
                    ui.set_min_size(area);
                    v.show(ui, s, m, lang, self.dock.cfg.wheel_zoom);
                });
        }
        if let Some((files, index, _)) = &mut s.chat.extra.viewer
            && let Some(file) = files.get_mut(*index)
            && file.id != v.entries[v.at].file.id
        {
            *file = v.entries[v.at].file.clone();
            file.post_id.clone_from(&v.entries[v.at].post);
        }
        if v.closing.is_some_and(|t| {
            ctx.style().animation_time <= 0. || t.elapsed() >= Duration::from_millis(120)
        }) {
            s.chat.extra.viewer = None;
            if v.jump {
                s.jump(v.entries[v.at].post.clone())
            } else if let Some(id) = v.focus {
                ctx.memory_mut(|m| m.request_focus(id))
            }
            self.viewer = None;
            ctx.request_repaint();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn beta21_portrait_uses_own_gallery(){
        let ctx=Context::default();
        let mut s=Controller::new(ctx.clone(),false);
        s.isolated=true;
        let id="u".repeat(26);
        s.chat.panel=Panel::Profile(id.clone());
        s.chat.users.insert(id.clone(),User{id:id.clone(),username:"demo".into(),last_picture_update:345,..Default::default()});
        feed::handle(&mut s,feed::Action::Portrait(id.clone()));
        let view=Viewer::open(&s,&ctx).unwrap();
        assert_eq!(view.entries.len(),1);
        assert_eq!(view.entries[0].author,id);
        assert_eq!(view.entries[0].at,345);
        assert!(view.entries[0].file.id.is_empty() && !view.more);
        s.chat.panel=Panel::Closed;
        assert!(Viewer::open(&s,&ctx).is_none());
    }
    #[test]
    fn gif24_hidden_and_reopened_release_textures() {
        let ctx=Context::default();
        theme(&ctx);
        let mut s=Controller::new(ctx.clone(),false);
        s.isolated=true;
        s.chat.current="room".into();
        let file=FileInfo{id:"gif".into(),mime_type:"image/gif".into(),..Default::default()};
        s.chat.feed.upsert(Post{id:"post".into(),channel_id:"room".into(),create_at:1,
            metadata:Some(Metadata{files:Some(vec![file.clone()]),..Default::default()}),..Default::default()});
        s.chat.extra.viewer=Some((vec![file],0,1.));
        let _=ctx.run(RawInput::default(), |_|{});
        let count=||ctx.tex_manager().read().num_allocated();
        let before=count();
        for _ in 0..50 {
            let mut v=Viewer::open(&s,&ctx).unwrap();
            let picture=v.picture.insert(FrameSet{
                frames:[Color32::RED,Color32::BLUE].map(|color|
                    (Arc::new(ColorImage::filled([256,128],color)),Duration::from_millis(50))).to_vec(),
                index:0,deadline:Instant::now(),textures:vec![]});
            let weak=Arc::downgrade(picture.current());
            let _=ctx.run(RawInput::default(),|ctx|{
                picture.sync(ctx,true);
                let id=picture.textures[0].1.id();
                IN_TRAY.set(true);
                picture.sync(ctx,false);
                IN_TRAY.set(false);
                assert_eq!(picture.index,0);
                picture.sync(ctx,false);
                assert_eq!(picture.index,1);
                assert_eq!(id,picture.textures[0].1.id());
                assert_eq!(count(),before+1);
            });
            drop(v);
            assert!(weak.upgrade().is_none());
            assert_eq!(count(),before);
        }
    }
    #[test]
    fn wheel_zoom_opt_in_and_ctrl_do_not_change_ui_scale() {
        for (on, ctrl) in [(false, false), (true, false), (false, true), (true, true)] {
            let ctx = Context::default();
            theme(&ctx);
            let mut s = Controller::new(ctx.clone(), false);
            s.isolated = true;
            s.chat.current = "room".into();
            let mut files = Vec::new();
            for n in 0..2 {
                let file = FileInfo {
                    id: format!("file{n}"),
                    mime_type: "image/png".into(),
                    ..Default::default()
                };
                files.push(file.clone());
                s.chat.feed.upsert(Post {
                    id: format!("p{n}"),
                    create_at: n + 1,
                    channel_id: "room".into(),
                    metadata: Some(Metadata {
                        files: Some(vec![file]),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }
            s.chat.extra.viewer = Some((files, 0, 1.));
            let mut viewer = Viewer::open(&s, &ctx).unwrap();
            viewer.picture = Some(FrameSet {
                frames: vec![(
                    Arc::new(ColorImage::filled([64, 64], Color32::RED)),
                    Duration::ZERO,
                )],
                index: 0,
                deadline: Instant::now(),
                textures: vec![],
            });
            let mut media = media::Media::default();
            for d in [-1., 1.] {
                let mods = if ctrl {
                    Modifiers::CTRL
                } else {
                    Modifiers::NONE
                };
                let raw = RawInput {
                    screen_rect: Some(place(0., 0., 900., 640.)),
                    events: vec![
                        Event::PointerMoved(pos2(385., 280.)),
                        Event::MouseWheel {
                            unit: MouseWheelUnit::Line,
                            delta: vec2(0., d),
                            modifiers: mods,
                        },
                    ],
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        viewer.show(ui, &mut s, &mut media, Lang(false), on);
                        assert_eq!(ctx.input(|i| i.smooth_scroll_delta), Vec2::ZERO);
                    });
                });
                assert_eq!(ctx.zoom_factor(), 1.);
                if !on && !ctrl {
                    assert_eq!(viewer.at, 1);
                    assert_eq!(viewer.zoom, 1.);
                    break;
                }
                assert_eq!(viewer.at, 0);
                if d < 0. {
                    assert!(viewer.zoom < 1.)
                } else {
                    assert!((viewer.zoom - 1.).abs() < 0.001)
                }
            }
        }
    }
    #[test]
    fn larger_preview_respects_canvas_and_dpi() {
        assert_eq!(fit_scale(vec2(1200., 700.), vec2(600., 350.), 1.25), 2.);
        assert_eq!(fit_scale(vec2(1200., 700.), vec2(600., 1400.), 1.25), 0.5);
        assert_eq!(fit_scale(vec2(1200., 700.), vec2(40., 40.), 2.), 2.);
    }
    #[test]
    fn boundaries_and_rotation() {
        let v = vec2(12., -28.);
        assert_eq!(rotate(rotate(v, 1), 3), v);
        let point = vec2(-52., 39.);
        let next = zoom_at(v, point, 3.);
        assert_eq!(zoom_at(next, point, 1. / 3.), v);
        assert_eq!(
            limited(next, vec2(50., 110.), vec2(100., 100.)),
            vec2(0., -5.)
        );
    }
    #[test]
    fn gallery_scopes_and_order() {
        let posts: Vec<_> = (0..128)
            .rev()
            .map(|n| Post {
                id: n.to_string(),
                channel_id: if n == 0 { "b" } else { "a" }.into(),
                create_at: n,
                root_id: if n % 2 == 0 { "1".into() } else { "".into() },
                metadata: Some(Metadata {
                    files: Some(vec![
                        FileInfo {
                            id: n.to_string(),
                            mime_type: "image/png".into(),
                            ..Default::default()
                        },
                        FileInfo::default(),
                    ]),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .collect();
        let all = collect(&posts, "a", None).0;
        assert_eq!(all.len(), 127);
        assert_eq!(all[126].at, 127);
        let thread = collect(&posts, "a", Some("1")).0;
        assert_eq!(thread.len(), 64);
        assert_eq!(thread[0].at, 1);
    }
    #[test]
    fn originals_and_transparency() {
        use image::{Frame, ImageFormat, RgbaImage, codecs::gif::GifEncoder};
        let key = MediaKey::Full("x".into());
        assert!(media::decode(&key, &[42; 63]).is_none());
        for (w, h, fmt) in [
            (240, 810, ImageFormat::WebP),
            (76, 16900, ImageFormat::Png),
            (3840, 2160, ImageFormat::Png),
            (7680, 4320, ImageFormat::Png),
            (1, 32769, ImageFormat::Png),
        ] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            RgbaImage::new(w, h).write_to(&mut bytes, fmt).unwrap();
            let decoded = media::decode(&key, bytes.get_ref());
            if h > 32768 {
                assert!(decoded.is_none());
                continue;
            }
            let pic = decoded.unwrap();
            assert_eq!(pic[0].0.size, [w as usize, h as usize]);
            assert_eq!(pic[0].0.pixels[0].a(), 0);
        }
        let mut bytes = vec![];
        GifEncoder::new(&mut bytes)
            .encode_frames([
                Frame::new(RgbaImage::new(4, 4)),
                Frame::new(RgbaImage::new(4, 4)),
            ])
            .unwrap();
        assert_eq!(media::decode(&key, &bytes).unwrap().len(), 2);
    }
}
