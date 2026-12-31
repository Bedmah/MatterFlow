//! Same-account drags are local until an explicit send. No upload API is used here.
use super::*;
use crate::controller::{Attachment, Chat};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::{

    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

pub(crate) struct Lease {
    handle: Option<std::fs::File>,
    dir: PathBuf,
}
impl Drop for Lease {
    fn drop(&mut self) {
        drop(self.handle.take());
        #[cfg(windows)] let _ = std::fs::remove_dir(&self.dir);
        #[cfg(target_os="macos")] let _ = std::fs::remove_dir_all(&self.dir);
    }
}
#[derive(Clone, PartialEq)]
struct Owner(u64, u64, u8, String, String, String, String);
impl Owner {
    fn current(s: &Controller) -> Self {
        Self(
            s.serial_session,
            s.chat.drag_nonce,
            s.slot,
            s.chat.dm_scope.clone(),
            s.chat.me.id.clone(),
            s.chat.team.clone(),
            s.api.as_ref().map(|a| a.base.clone()).unwrap_or_default(),
        )
    }
}
pub(super) struct Drag {
    owner: Owner,
    source: String,
    files: Vec<FileInfo>,
    hovering: Option<(String, Instant)>,
    pub preview: Option<String>,
    pub target: Option<String>,
    over_folder: bool,
    invalid: Option<Error>,
    scroll: Vec<(Id, egui::scroll_area::State)>,
}
struct Task {
    owner: Owner,
    source: String,
    dest: String,
    files: Vec<FileInfo>,
    bytes: Arc<AtomicU64>,
    total: u64,
    job: tokio::task::JoinHandle<()>,
    result: tokio::sync::oneshot::Receiver<Result<Vec<Attachment>, Error>>,
}
impl Drop for Task {
    fn drop(&mut self) {
        self.job.abort()
    }
}
#[derive(Default)]
pub(crate) struct Relay {
    pub(super) drag: Option<Drag>,
    task: Option<Task>,
}
impl Relay {
    pub(super) fn busy_update(&self)->bool { self.task.is_some() || self.drag.is_some() }
    pub fn pending(&self, id: &str) -> bool {
        self.task.as_ref().is_some_and(|t| t.dest == id)
    }
    pub fn cancel(&mut self) {
        self.drag = None;
        self.task = None
    }
}
fn allowed(c: &Chat, id: &str) -> bool {
    !id.is_empty()
        && c.channels.iter().any(|ch| ch.id == id && ch.delete_at == 0)
        && (c.members.is_empty() || c.members.contains_key(id))
}
fn check(c: &Chat, source: &str, dest: &str, items: &[FileInfo]) -> Result<u64, Error> {
    let cfg = &c.extra.cfg;
    if !allowed(c, dest)
        || !allowed(c, source)
        || c.outbox.contains_key(dest)
        || cfg["EnableFileAttachments"] == false
        || cfg["EnableFileAttachments"] == "false"
    {
        return Err(Error::Forbidden);
    }
    if items.is_empty() || items.len() + c.attached.get(dest).map_or(0, Vec::len) > 10 {
        return Err(Error::TooLarge);
    }
    let n = &cfg["MaxFileSize"];
    let max = n
        .as_u64()
        .or_else(|| n.as_str()?.parse().ok())
        .unwrap_or(u64::MAX);
    let mut total = 0u64;
    for f in items {
        if f.id.is_empty() || f.size <= 0 || c.removals.contains(&f.post_id) {
            return Err(Error::Missing);
        }
        if f.size as u64 > max {
            return Err(Error::TooLarge);
        }
        if matterflow::files::safe_name(&f.name) != f.name {
            return Err(Error::LocalFile);
        }
        total = total.checked_add(f.size as u64).ok_or(Error::TooLarge)?;
    }
    Ok(total)
}
pub(super) fn begin(s: &mut Controller, files: Vec<FileInfo>, ctx: &Context) {
    begin_from(s, files, ctx, s.chat.current.clone());
}
pub(super) fn begin_from(s: &mut Controller, files: Vec<FileInfo>, ctx: &Context, source:String) {
    if files.is_empty() || s.api.is_none() || s.relay.drag.is_some() {
        return;
    }
    if ctx.viewport_id() != ViewportId::ROOT {
        super::transfer::start(s, files, ctx);
        return;
    }
    s.relay.drag = Some(Drag {
        owner: Owner::current(s),
        source,
        files,
        hovering: None,
        preview: None,
        target: None,
        invalid: None,
        over_folder: false,
        scroll: vec![],
    });
    ctx.request_repaint();
}
impl Drag {
    pub fn reset(&mut self) {
        self.target = None;
        self.invalid = None;
        self.over_folder = false;
    }
    pub fn folder(&mut self, ui: &Ui, rect: Rect, key: &str) {
        let hovered = hot(ui, rect);
        glow(ui, rect, key, hovered, true);
        if !hovered {
            return;
        }
        self.over_folder = true;
        if self.hovering.as_ref().is_none_or(|(k, _)| k != key) {
            self.hovering = Some((key.into(), Instant::now()));
        }
        let elapsed = self.hovering.as_ref().unwrap().1.elapsed();
        if elapsed >= Duration::from_millis(600) {
            if self.preview.as_deref() != Some(key) {
                self.preview = Some(key.to_owned());
                ui.ctx().request_repaint();
            }
        } else {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(600) - elapsed)
        }
    }
    pub fn chat(&mut self, ui: &Ui, b: &Response, s: &Controller, id: &str) {
        let hit = hot(ui, b.interact_rect);
        if hit {
            self.invalid = if s.relay.task.is_some() {
                Some(Error::Forbidden)
            } else {
                check(&s.chat, &self.source, id, &self.files).err()
            };
            self.target = self.invalid.is_none().then(|| id.into());
        }
        glow(ui, b.interact_rect, b.id, hit, !hit || self.invalid.is_none());
    }
    pub fn scroll_area(&mut self, ui: &Ui, area: ScrollArea, id: Id) -> ScrollArea {
        let r = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let Some(p) = ui.ctx().pointer_interact_pos().filter(|p| r.contains(*p)) else {
            return area;
        };
        let rate = ((p.y - r.bottom() + 42.).max(0.) - (r.top() + 42. - p.y).max(0.)) / 42.;
        if rate == 0. {
            return area;
        }
        let state = egui::scroll_area::State::load(ui.ctx(), id).unwrap_or_default();
        let y = state.offset.y;
        if !self.scroll.iter().any(|(i, _)| *i == id) {
            self.scroll.push((id, state));
        }
        ui.ctx().request_repaint();
        area.vertical_scroll_offset((y + rate * 660. * ui.input(|i| i.stable_dt.min(0.04))).max(0.))
    }
    fn restore(&mut self, ctx: &Context) {
        for (id, state) in self.scroll.drain(..) {
            state.store(ctx, id)
        }
    }
}
fn hot(ui: &Ui, r: Rect) -> bool {
    ui.ctx().pointer_interact_pos().is_some_and(|p| {
        r.intersect(ui.clip_rect()).contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
    })
}
fn glow(ui: &Ui, r: Rect, key: impl std::hash::Hash, over: bool, ok: bool) {
    let k = motion::level(ui.ctx(), ui.id().with(("file-hover", key)), over, false);
    if k <= 0. {
        return;
    }
    let col = if ok { acc_color() } else { bad_color() };
    let r = r.shrink(2.);
    ui.painter().rect_filled(r, 9, col.gamma_multiply(k * 0.14));
    ui.painter().rect_stroke(
        r,
        9,
        Stroke::new(1.3_f32, col.gamma_multiply(k)),
        StrokeKind::Inside,
    );
}

async fn fetch(
    api: matterflow::api::Api,
    files: Vec<FileInfo>,
    bytes: Arc<AtomicU64>,
) -> Result<Vec<Attachment>, Error> {
    let mut result = Vec::with_capacity(files.len());
    for f in files {
        let dir = std::env::temp_dir().join(format!("mf-{:032x}", rand::random::<u128>()));
        matterflow::files::local(&dir)?;
        if matterflow::files::safe_name(&f.name) != f.name {
            return Err(Error::LocalFile);
        }
        std::fs::create_dir(&dir).map_err(|_| Error::LocalFile)?;
        let mut lease = Lease { dir, handle: None };
        let path = lease.dir.join(&f.name);
        // FILE_FLAG_DELETE_ON_CLOSE | FILE_ATTRIBUTE_TEMPORARY. Readers share deletion.
        #[cfg(target_os="macos")]
        let handle = {use std::os::unix::fs::OpenOptionsExt;std::fs::File::options().create_new(true).read(true).write(true).mode(0o600).open(&path).map_err(|_|Error::LocalFile)?};
        #[cfg(windows)]
        let handle = std::fs::File::options()
            .create_new(true)
            .read(true)
            .write(true)
            .custom_flags(0x04000000 | 0x100)
            .share_mode(1 | 4)
            .open(&path)
            .map_err(|_| Error::LocalFile)?;
        let mut out = tokio::fs::File::from_std(handle);
        let base = bytes.load(Ordering::Relaxed);
        api.download_into(&f, &mut out, |n, _| {
            bytes.store(base + n, Ordering::Relaxed)
        })
        .await?;
        lease.handle = Some(out.into_std().await);
        matterflow::files::mark_download(&path)?;
        result.push(Attachment {
            selected: None,
            id: rand::random(),
            path,
            image: None,
            uploaded: None,
            _lease: Some(Arc::new(lease)),
        });
    }
    Ok(result)
}
fn drop_on(s: &mut Controller, ctx: &Context, drag: Drag, dest: String) -> Result<(), Error> {
    if s.relay.task.is_some() || drag.owner != Owner::current(s) {
        return Err(Error::Forbidden);
    }
    let total = check(&s.chat, &drag.source, &dest, &drag.files)?;
    let api = s.api.clone().ok_or(Error::Network)?;
    let (tx, result) = tokio::sync::oneshot::channel();
    let bytes = Arc::new(AtomicU64::new(0));
    let progress = bytes.clone();
    let files = drag.files.clone();
    let repaint = ctx.clone();
    let job = s.rt.spawn(async move {
        let outcome = fetch(api, files, progress).await;
        let _ = tx.send(outcome);
        repaint.request_repaint();
    });
    s.relay.task = Some(Task {
        owner: drag.owner,
        source: drag.source,
        dest: dest.clone(),
        files: drag.files,
        bytes,
        total,
        job,
        result,
    });
    // A gallery can sit above a chat preview. Keep it on cancelled
    // drags, but don't leave its modal over the destination draft.
    if s.chat.peek.is_some() {
        s.close_peek();
    }
    s.dismiss();
    if s.chat.current != dest || s.chat.parked_chat || s.chat.extra.context {
        s.open(dest)
    }
    Ok(())
}
fn poll(s: &mut Controller) {
    use tokio::sync::oneshot::error::TryRecvError;
    let Some(mut t) = s.relay.task.take() else {
        return;
    };
    if t.owner != Owner::current(s) {
        return;
    }
    if let Err(e) = check(&s.chat, &t.source, &t.dest, &t.files) {
        s.error = Some(e);
        return;
    }
    match t.result.try_recv() {
        Ok(Ok(items)) => s
            .chat
            .attached
            .entry(t.dest.clone())
            .or_default()
            .extend(items),
        Ok(Err(e)) => s.error = Some(e),
        Err(TryRecvError::Closed) => s.error = Some(Error::Network),
        Err(TryRecvError::Empty) => s.relay.task = Some(t),
    }
}

pub(super) fn pre(ctx: &Context, s: &mut Controller) {
    let cancel = (s.relay.drag.is_some() || s.relay.task.is_some())
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    if cancel {
        if let Some(mut d) = s.relay.drag.take() {
            d.restore(ctx);
            ctx.stop_dragging();
        } else {
            s.relay.task = None
        }
        ctx.request_repaint();
        return;
    }
    poll(s);
    if s.relay.drag.is_some() {
        let mut d = s.relay.drag.take().unwrap();
        let (down, up, point, focus) = ctx.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.latest_pos(),
                i.focused,
            )
        });
        if d.owner != Owner::current(s)
            || (!down && !up)
            || !focus
            || ctx.input(|i| i.pointer.secondary_down())
        {
            d.restore(ctx);
            ctx.stop_dragging();
            return;
        }
        if down && point.is_none_or(|p| !ctx.content_rect().contains(p)) {
            d.restore(ctx);
            super::transfer::start(s, d.files, ctx);
            return;
        }
        d.reset();
        s.relay.drag = Some(d);
    }
}
pub(super) fn finish(ctx: &Context, s: &mut Controller, l: Lang) -> bool {
    let mut opened = false;
    if let Some(mut d) = s.relay.drag.take() {
        if !d.over_folder {
            d.hovering = None;
        }
        if ctx.input(|i| i.pointer.primary_released()) {
            if !d.over_folder
                && let Some(dest) = d.target.take()
            {
                match drop_on(s, ctx, d, dest) {
                    Ok(()) => opened = true,
                    Err(e) => s.error = Some(e),
                }
            } else {
                d.restore(ctx);
                if s.relay.task.is_none() && let Some(reason) = d.invalid {
                    s.error = Some(reason);
                }
            }
            ctx.request_repaint();
        } else {
            if let Some(p) = ctx.pointer_interact_pos() {
                let size = vec2(235., 54.);
                let bounds = ctx.content_rect().shrink(5.);
                let at = pos2(
                    if p.x + size.x + 16. > bounds.right() {
                        p.x - size.x - 14.
                    } else {
                        p.x + 14.
                    },
                    (p.y + 16.).min(bounds.bottom() - size.y),
                )
                .max(bounds.min);
                let r = Rect::from_min_size(at, size);
                let painter =
                    ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("draft-drag")));
                painter.rect_filled(r.translate(vec2(0., 3.)), 12, Color32::from_black_alpha(30));
                painter.rect_filled(r, 12, surface_color().gamma_multiply(0.96));
                let ink = if d.invalid.is_some() { bad_color() } else { acc_color() };
                painter.rect_stroke(
                    r,
                    12,
                    Stroke::new(1_f32, ink.gamma_multiply(0.5)),
                    StrokeKind::Inside,
                );
                let c = r.left_center() + vec2(26., 0.);
                painter.circle_filled(c, 17., ink.gamma_multiply(0.14));
                let f = &d.files[0];
                let icon = if d.invalid.is_some() {
                    "x"
                } else if d.target.is_some() {
                    "plus"
                } else if f.mime_type.starts_with("image/") {
                    "image"
                } else {
                    "file-text"
                };
                let overlay = Ui::new(
                    ctx.clone(),
                    Id::new("drag-icon"),
                    UiBuilder::new()
                        .layer_id(painter.layer_id())
                        .max_rect(r)
                        .sense(Sense::hover()),
                );
                mark(&overlay, c, icon, 18., ink);
                let title = if d.files.len() == 1 {
                    f.name.clone()
                } else {
                    format!("{}  +{}", f.name, d.files.len() - 1)
                };
                truncated(
                    &overlay,
                    r.min + vec2(51., 17.),
                    &title,
                    semibold(14.),
                    txt_color(),
                    172.,
                );
                let mut info = f.clone();
                info.size = d
                    .files
                    .iter()
                    .fold(0i64, |sum, f| sum.saturating_add(f.size));
                let label = if let Some(reason) = d.invalid {
                    match reason {
                        Error::LocalFile => l.t("Проверьте имя файла", "Check file name"),
                        Error::TooLarge => l.t("Превышен лимит", "Limit exceeded"),
                        Error::Missing => l.t("Файл недоступен", "File unavailable"),
                        _ if s.relay.task.is_some() => l.t("Идёт перенос", "Transfer in progress"),
                        _ => l.t("Недоступно", "Unavailable"),
                    }
                } else if d.over_folder {
                    l.t("Открыть папку", "Open folder")
                } else if d.target.is_some() {
                    l.t("В черновик", "Add to draft")
                } else {
                    l.t("В другой чат", "To another chat")
                };
                truncated(
                    &overlay,
                    r.min + vec2(51., 36.),
                    &format!("{} · {}", feed::file_size(&info, l), label),
                    font(12.),
                    if d.invalid.is_some() { ink } else { dim_color() },
                    174.,
                );
                ctx.set_cursor_icon(if d.invalid.is_some() {
                    CursorIcon::NotAllowed
                } else if d.target.is_some() {
                    CursorIcon::Copy
                } else {
                    CursorIcon::Grabbing
                });
            }
            s.relay.drag = Some(d);
        }
    }
    if let Some(t) = &s.relay.task {
        let mut cancel = false;
        let part = t.bytes.load(Ordering::Relaxed) as f32 / t.total.max(1) as f32;
        Area::new(Id::new("read-original"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0., -80.))
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(l.t("В черновик", "Adding to draft"));
                        ui.add(ProgressBar::new(part).desired_width(104.).show_percentage());
                        cancel = ui.button(l.t("Отмена", "Cancel")).clicked();
                    });
                });
            });
        if cancel {
            s.relay.task = None
        }
        ctx.request_repaint_after(Duration::from_millis(75));
    }
    opened
}

#[cfg(test)]
mod tests {
    use super::*;
    use matterflow::api::Api;
    use sha2::{Digest, Sha256};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };
    fn setup() -> (Context, Controller, TcpListener) {
        let net = TcpListener::bind("127.0.0.1:0").unwrap();
        let ctx = Context::default();
        let mut s = Controller::new(ctx.clone(), false);
        s.isolated = true;
        s.api = Some(Api::new(&format!("http://{}", net.local_addr().unwrap())).unwrap());
        s.chat.me.id = "m".repeat(26);
        for (i, k) in ["D", "G", "P", "O"].into_iter().enumerate() {
            let id = i.to_string().repeat(26);
            s.chat.channels.push(Channel {
                id: id.clone(),
                kind: k.into(),
                ..Default::default()
            });
            *s.chat.drafts.text(&id) = "**Текст** 🙂".into();
            s.chat.drafts.1.insert(id, "reply".into());
        }
        s.chat.current = "0".repeat(26);
        (ctx, s, net)
    }
    fn item(n: usize, name: &str, size: usize) -> FileInfo {
        FileInfo {
            id: format!("{n:026}"),
            size: size as i64,
            name: name.into(),
            ..Default::default()
        }
    }
    fn http(
        sock: TcpListener,
        data: Vec<Vec<u8>>,
        slow: bool,
    ) -> std::thread::JoinHandle<Vec<String>> {
        std::thread::spawn(move || {
            let mut seen = vec![];
            sock.set_nonblocking(true).unwrap();
            let start = Instant::now();
            let mut uploads = 0;
            while start.elapsed() < Duration::from_secs(30) {
                let Ok((mut stream, _)) = sock.accept() else {
                    std::thread::sleep(Duration::from_millis(3));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut headers = String::new();
                loop {
                    let mut part = String::new();
                    reader.read_line(&mut part).unwrap();
                    if part.trim().is_empty() {
                        break;
                    }
                    headers += &part;
                }
                let path = line.split_whitespace().nth(1).unwrap();
                seen.push(line.trim().to_owned());
                let body = if let Some(id) = path.strip_prefix("/api/v4/files/") {
                    assert!(line.starts_with("GET "));
                    if slow {
                        std::thread::sleep(Duration::from_millis(220))
                    }
                    &data[id.parse::<usize>().unwrap()][..]
                } else if path.starts_with("/api/v4/channels/") {
                    seen.pop();
                    &br#"{"order":[],"posts":{}}"#[..]
                } else if path.starts_with("/api/v4/config/") {
                    &b"{}"[..]
                } else if line.starts_with("POST /api/v4/files ") {
                    let len = headers
                        .to_lowercase()
                        .lines()
                        .find_map(|s| s.strip_prefix("content-length: "))
                        .unwrap()
                        .parse::<usize>()
                        .unwrap();
                    let mut raw = vec![0; len];
                    reader.read_exact(&mut raw).unwrap();
                    let ix = raw.windows(10).position(|s| s == b"filename=\"").unwrap();
                    let lo = ix + raw[ix..].windows(4).position(|s| s == b"\r\n\r\n").unwrap() + 4;
                    let hi = raw.windows(4).rposition(|s| s == b"\r\n--").unwrap();
                    assert_eq!(Sha256::digest(&raw[lo..hi]), Sha256::digest(&data[uploads]));
                    uploads += 1;
                    &br#"{"file_infos":[{"id":"ffffffffffffffffffffffffff"}]}"#[..]
                } else {
                    panic!("unexpected {line}")
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
                if uploads == data.len() || slow && path.starts_with("/api/v4/files/") {
                    break;
                }
            }
            seen
        })
    }
    #[test]
    fn original_bytes_and_manual_upload_only() {
        let (ctx, mut s, sock) = setup();
        let names = [
            "Отчёт 1.pdf",
            "Макет.docx",
            "2026.xlsx",
            "архив.zip",
            "тест.ps1",
            "пример.txt",
            "Снимок.png",
            "Фото.jpeg",
            "анимация.gif",
            "Клип.mp4",
            "тип.abc789",
            "пример.txt",
        ];
        let dir = std::env::var_os("MF_DROP_FIXTURES").map(PathBuf::from);
        let all: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                if let Some(dir) = &dir {
                    std::fs::read(dir.join(name)).unwrap()
                } else {
                    vec![i as u8; 4242 + i]
                }
            })
            .collect();
        let api = s.api.clone().unwrap();
        let server = http(sock, all.clone(), false);
        let dest = "1".repeat(26);
        let mut paths = Vec::new();
        for range in [0..9, 9..12] {
            let items = range
                .clone()
                .map(|i| item(i, names[i], all[i].len()))
                .collect();
            begin(&mut s, items, &ctx);
            let d = s.relay.drag.take().unwrap();
            drop_on(&mut s, &ctx, d, dest.clone()).unwrap();
            s.chat.current = "2".repeat(26);
            let start = Instant::now();
            while s.relay.task.is_some() {
                poll(&mut s);
                std::thread::sleep(Duration::from_millis(4));
                assert!(start.elapsed() < Duration::from_secs(10));
            }
            assert!(
                s.chat.outbox.is_empty() && s.chat.attached.len() == 1,
                "{:?}",
                s.error
            );
            for (id, text) in &s.chat.drafts.1 {
                assert_eq!(text, "reply");
                assert_eq!(s.chat.drafts.get(id), "**Текст** 🙂")
            }
            let attachments = s.chat.attached.remove(&dest).unwrap();
            assert_eq!(attachments.len(), range.len());
            for (i, a) in range.zip(attachments) {
                assert_eq!(a.path.file_name().unwrap().to_str().unwrap(), names[i]);
                let bytes = std::fs::read(&a.path).unwrap();
                assert_eq!(Sha256::digest(&bytes), Sha256::digest(&all[i]));
                println!(
                    "SHA|{}|{}|{:x}",
                    names[i],
                    bytes.len(),
                    Sha256::digest(&bytes)
                );
                paths.push(a.path.clone());
                // Only this explicit test action may POST. Server hashes the received multipart bytes.
                s.rt.block_on(api.upload_path(&dest, &a.path, |_, _| {}))
                    .unwrap();
            }
        }
        assert!(
            paths
                .iter()
                .all(|p| !p.exists() && !p.parent().unwrap().exists())
        );
        let requests = server.join().unwrap();
        assert_eq!(
            requests.iter().filter(|s| s.starts_with("POST ")).count(),
            12
        );
        assert!(
            requests
                .iter()
                .take(9)
                .all(|s| s.starts_with("GET /api/v4/files/"))
        );
    }
    #[test]
    fn escape_and_folder_release_never_attach() {
        let (ctx, mut s, sock) = setup();
        let initial = s.chat.current.clone();
        for key in ["all", "unread", "jira", "local-2"] {
            begin(&mut s, vec![item(1, "пример.txt", 7)], &ctx);
            let d = s.relay.drag.as_mut().unwrap();
            d.preview = Some(key.into());
            d.over_folder = true;
            d.target = Some("b".repeat(26));
            let mut input = egui::RawInput::default();
            input.events.push(egui::Event::PointerButton {
                pos: pos2(42., 80.),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            });
            let _ = ctx.run(input, |ctx| {
                assert!(!finish(ctx, &mut s, Lang(false)));
            });
            assert!(s.relay.drag.is_none() && s.relay.task.is_none());
        }
        begin(&mut s, vec![item(1, "пример.txt", 7)], &ctx);
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let _ = ctx.run(input, |ctx| pre(ctx, &mut s));
        assert!(
            s.relay.drag.is_none()
                && s.relay.task.is_none()
                && s.chat.attached.is_empty()
                && s.chat.outbox.is_empty()
        );
        assert_eq!(initial, s.chat.current);
        sock.set_nonblocking(true).unwrap();
        assert!(sock.accept().is_err());
    }
    #[test]
    fn cancelled_slow_or_changed_session() {
        for change in 0..3 {
            let (ctx, mut s, sock) = setup();
            let th = http(sock, vec![vec![2; 17]], true);
            let dest = "1".repeat(26);
            begin(&mut s, vec![item(0, "test.txt", 17)], &ctx);
            let d = s.relay.drag.take().unwrap();
            drop_on(&mut s, &ctx, d, dest.clone()).unwrap();
            std::thread::sleep(Duration::from_millis(85));
            match change {
                0 => s.relay.cancel(),
                1 => s.serial_session += 1,
                _ => s.chat.channels.retain(|c| c.id != dest),
            }
            poll(&mut s);
            assert_eq!(th.join().unwrap().len(), 1);
            poll(&mut s);
            assert!(
                s.chat.attached.is_empty() && s.chat.outbox.is_empty() && s.relay.task.is_none()
            );
        }
    }
    #[test]
    fn limits_and_forbidden() {
        let (_, mut s, _) = setup();
        let dest = "1".repeat(26);
        for name in ["..\\bad.txt", "NUL", "evil.url", "x.ps1:stream"] {
            assert!(check(&s.chat, &s.chat.current, &dest, &[item(0, name, 10)]).is_err())
        }
        let one = item(0, "script.ps1", 100);
        assert!(check(&s.chat, &s.chat.current, &dest, &vec![one.clone(); 11]).is_err());
        s.chat.extra.cfg = serde_json::json!({"MaxFileSize":"99"});
        assert_eq!(
            check(&s.chat, &s.chat.current, &dest, std::slice::from_ref(&one)),
            Err(Error::TooLarge)
        );
        s.chat.extra.cfg = serde_json::json!({"EnableFileAttachments":"false"});
        assert_eq!(
            check(&s.chat, &s.chat.current, &dest, &[one]),
            Err(Error::Forbidden)
        );
    }
}
