//! Extra wl_data_device on winit's *existing* connection. A new connection
//! cannot receive the focused surface's clipboard or drag offers. Winit reads
//! the socket. After startup, we dispatch only pending events on our queue.
use eframe::egui::{Context, Id, Pos2, Rect};
use matterflow::api::{Error, Result};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    io::{self, Read},
    os::{fd::AsFd, unix::net::UnixStream},
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::Backend,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_offer::{self, WlDataOffer},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use winit::event_loop::OwnedDisplayHandle;

#[path = "wayland_output.rs"]
mod output;
pub(super) use output::copy_image;
pub(crate) use output::pump_wayland_output;

const URI: &str = "text/uri-list";
const URI_LIMIT: usize = 256 * 1024;
const IMAGE_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Default)]
struct Offer {
    proxy: Option<WlDataOffer>,
    uri: bool,
    image: Option<String>,
    text: Option<String>,
}
impl Offer {
    fn advertise(&mut self, mime: String) {
        match mime.as_str() {
            URI => self.uri = true,
            "image/png" => self.image = Some(mime),
            "image/jpeg" | "image/webp" if self.image.is_none() => self.image = Some(mime),
            "text/plain;charset=utf-8" | "text/plain;charset=UTF-8" => self.text = Some(mime),
            "text/plain" | "UTF8_STRING" if self.text.is_none() => self.text = Some(mime),
            _ => {}
        }
    }
    fn receive(&self, mime: &str) -> Result<UnixStream> {
        let proxy = self.proxy.as_ref().ok_or(Error::LocalFile)?;
        let (reader, writer) = UnixStream::pair().map_err(|_| Error::LocalFile)?;
        proxy.receive(mime.to_owned(), writer.as_fd());
        proxy
            .backend()
            .upgrade()
            .ok_or(Error::LocalFile)?
            .flush()
            .map_err(|_| Error::LocalFile)?;
        Ok(reader)
    }
}
impl Drop for Offer {
    fn drop(&mut self) {
        if let Some(proxy) = self.proxy.take() {
            proxy.destroy();
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Formats {
    pub seq: u32,
    pub text: bool,
    pub image: bool,
    pub files: bool,
}
// Workers may issue a receive only while holding this lock. The lock protects
// the foreign display's lifetime. Only the detached fd escapes the lock.
static CLIP: Mutex<Option<(u32, Offer)>> = Mutex::new(None);
pub(super) fn formats() -> Option<Formats> {
    CLIP.lock().unwrap().as_ref().map(|(seq, o)| Formats {
        seq: *seq,
        text: o.text.is_some(),
        image: o.image.is_some(),
        files: o.uri,
    })
}
pub(super) fn active() -> bool {
    formats().is_some()
}

fn read(seq: u32, text: bool) -> Result<Vec<u8>> {
    let (mut stream, limit) = {
        let clip = CLIP.lock().unwrap();
        let (_, o) = clip
            .as_ref()
            .filter(|(s, _)| *s == seq)
            .ok_or(Error::LocalFile)?;
        let (mime, limit) = if text {
            (o.text.as_deref(), 1024 * 1024)
        } else if o.uri {
            (Some(URI), URI_LIMIT)
        } else {
            (o.image.as_deref(), IMAGE_LIMIT)
        };
        (o.receive(mime.ok_or(Error::LocalFile)?)?, limit)
    };
    let deadline = Instant::now() + Duration::from_millis(if text { 250 } else { 3500 });
    let mut bytes = Vec::new();
    let mut buf = [0; 16384];
    loop {
        stream
            .set_read_timeout(Some(deadline.saturating_duration_since(Instant::now())))
            .map_err(|_| Error::LocalFile)?;
        let n = stream.read(&mut buf).map_err(|_| Error::LocalFile)?;
        if n == 0 {
            return Ok(bytes);
        }
        if n + bytes.len() > limit {
            return Err(Error::TooLarge);
        }
        bytes.extend_from_slice(&buf[..n]);
    }
}
pub(super) fn text(seq: u32) -> Option<String> {
    String::from_utf8(read(seq, true).ok()?).ok()
}
pub(super) fn image(seq: u32) -> Result<image::RgbaImage> {
    let bytes = read(seq, false)?;
    let reader = image::ImageReader::new(io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|_| Error::LocalFile)?;
    let (w, h) = reader.into_dimensions().map_err(|_| Error::LocalFile)?;
    if w.saturating_mul(h) > 32_000_000 {
        return Err(Error::TooLarge);
    }
    image::load_from_memory(&bytes)
        .map(|im| im.into_rgba8())
        .map_err(|_| Error::LocalFile)
}
pub(super) fn files(seq: u32) -> Result<Vec<PathBuf>> {
    paths(&read(seq, false)?)
}
fn paths(bytes: &[u8]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for line in std::str::from_utf8(bytes)
        .map_err(|_| Error::LocalFile)?
        .lines()
    {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let url = url::Url::parse(line).map_err(|_| Error::LocalFile)?;
        if url.scheme() != "file"
            || url.host_str().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::LocalFile);
        }
        let path = url.to_file_path().map_err(|_| Error::LocalFile)?;
        matterflow::files::local(&path)?;
        if out.len() >= 10 {
            return Err(Error::TooLarge);
        }
        out.push(path);
    }
    if out.is_empty() {
        return Err(Error::LocalFile);
    }
    Ok(out)
}

struct Drag {
    offer: Offer,
    pos: Pos2,
    copy: bool,
}
struct Pending {
    drag: Drag,
    stream: UnixStream,
    bytes: Vec<u8>,
    deadline: Instant,
}
impl Pending {
    fn poll(&mut self) -> Option<Result<Vec<PathBuf>>> {
        let mut buf = [0; 8192];
        while Instant::now() < self.deadline {
            match self.stream.read(&mut buf) {
                Ok(0) => return Some(paths(&self.bytes)),
                Ok(n) if self.bytes.len() + n <= URI_LIMIT => {
                    self.bytes.extend_from_slice(&buf[..n])
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return None,
                _ => break,
            }
        }
        Some(Err(Error::LocalFile))
    }
}
struct FrameDrag {
    pos: Pos2,
    target: Option<Id>,
    result: Option<Result<Vec<PathBuf>>>,
}
thread_local! { static DRAG: RefCell<Option<FrameDrag>> = const { RefCell::new(None) }; }
pub(super) fn drag(id: Id, zone: Rect) -> Option<(Pos2, bool)> {
    DRAG.with_borrow_mut(|drag| {
        let d = drag.as_mut()?;
        if !zone.contains(d.pos) || *d.target.get_or_insert(id) != id {
            return None;
        }
        Some((d.pos, d.result.is_some()))
    })
}
pub(super) fn take_drop() -> Option<Result<Vec<PathBuf>>> {
    DRAG.take().and_then(|d| d.result)
}

#[derive(Default)]
struct State {
    surface: usize,
    manager: Option<WlDataDeviceManager>,
    seat: Option<WlSeat>,
    keyboard: Option<wayland_client::protocol::wl_keyboard::WlKeyboard>,
    pointer: Option<wayland_client::protocol::wl_pointer::WlPointer>,
    device: Option<WlDataDevice>,
    drop_device: Option<WlDataDevice>,
    next: Offer,
    drag: Option<Drag>,
    pending: Option<Pending>,
}
impl State {
    fn take(&mut self, proxy: Option<WlDataOffer>) -> Offer {
        if self.next.proxy == proxy {
            std::mem::take(&mut self.next)
        } else {
            Offer::default()
        }
    }
    fn update(&mut self, zoom: f32) {
        let last = DRAG.take();
        if let Some(p) = &mut self.pending {
            // Pin a pending transfer to the account and channel under the
            // pointer at drop time, even if the source takes time to reply.
            let target = match last {
                None => None,
                Some(d) if d.target.is_some() => d.target,
                Some(_) => {
                    self.pending = None;
                    return;
                }
            };
            let result = p.poll();
            if let Some(result) = result {
                if result.is_ok()
                    && p.drag.copy
                    && let Some(o) = &p.drag.offer.proxy
                    && o.version() >= 3
                {
                    o.finish();
                }
                DRAG.set(Some(FrameDrag {
                    pos: p.drag.pos / zoom,
                    target,
                    result: Some(result),
                }));
                self.pending = None;
            } else {
                DRAG.set(Some(FrameDrag {
                    pos: p.drag.pos / zoom,
                    target,
                    result: None,
                }));
            }
        } else if let Some(d) = &self.drag {
            DRAG.set(Some(FrameDrag {
                pos: d.pos / zoom,
                target: None,
                result: None,
            }));
        }
    }
}

wayland_client::delegate_noop!(State: ignore WlDataDeviceManager);
impl Dispatch<WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        reg: &WlRegistry,
        ev: wl_registry::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = ev
        {
            match interface.as_str() {
                "wl_seat" if s.seat.is_none() => {
                    s.seat = Some(reg.bind(name, version.min(5), q, ()))
                }
                "wl_data_device_manager" if s.manager.is_none() => {
                    s.manager = Some(reg.bind(name, version.min(3), q, ()))
                }
                _ => return,
            }
            if let (Some(m), Some(seat)) = (&s.manager, &s.seat) {
                s.device = Some(m.get_data_device(seat, q, ()));
            }
        }
    }
}
impl Dispatch<WlDataOffer, ()> for State {
    fn event(
        s: &mut Self,
        proxy: &WlDataOffer,
        ev: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match ev {
            wl_data_offer::Event::Offer { mime_type } if s.next.proxy.as_ref() == Some(proxy) => {
                s.next.advertise(mime_type)
            }
            wl_data_offer::Event::Action { dnd_action } => {
                if let Some(d) = &mut s.drag
                    && d.offer.proxy.as_ref() == Some(proxy)
                {
                    d.copy = dnd_action == wayland_client::WEnum::Value(DndAction::Copy);
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<WlDataDevice, ()> for State {
    wayland_client::event_created_child!(State, WlDataDevice, [0 => (WlDataOffer, ())]);
    fn event(
        s: &mut Self,
        _: &WlDataDevice,
        ev: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_device::Event::*;
        match ev {
            DataOffer { id } => {
                s.next = Offer::default();
                s.next.proxy = Some(id);
            }
            Selection { id } => {
                let mut clip = CLIP.lock().unwrap();
                let seq = clip.as_ref().map_or(1, |(seq, _)| seq.wrapping_add(1));
                *clip = Some((seq, s.take(id)));
            }
            Enter {
                serial,
                x,
                y,
                id,
                surface,
            } => {
                s.drag = None;
                let offer = s.take(id);
                if let Some(o) = &offer.proxy
                    && offer.uri
                    && surface.id().as_ptr() as usize == s.surface
                {
                    o.accept(serial, Some(URI.into()));
                    if o.version() >= 3 {
                        o.set_actions(DndAction::Copy, DndAction::Copy);
                    }
                    s.drag = Some(Drag {
                        offer,
                        pos: Pos2::new(x as f32, y as f32),
                        copy: false,
                    });
                }
            }
            Motion { x, y, .. } => {
                if let Some(d) = &mut s.drag {
                    d.pos = Pos2::new(x as f32, y as f32);
                }
            }
            Leave => s.drag = None,
            Drop => {
                if let Some(drag) = s.drag.take()
                    && let Ok(stream) = drag.offer.receive(URI)
                    && stream.set_nonblocking(true).is_ok()
                {
                    DRAG.set(None);
                    s.pending = Some(Pending {
                        drag,
                        stream,
                        bytes: Vec::new(),
                        deadline: Instant::now() + Duration::from_secs(2),
                    });
                }
            }
            _ => {}
        }
    }
}

// Weston 13 routes drag enter to the newest device, but only the last
// selection offer in its newest-first broadcast can transfer bytes. Register
// before egui's text clipboard, then add a drag target once the window exists.
// Keep the display alive even if the native event loop exits early.
#[derive(Default)]
pub(super) struct Bridge(Option<(EventQueue<State>, State, OwnedDisplayHandle)>);
thread_local! { static EARLY: RefCell<Option<Bridge>> = const { RefCell::new(None) }; }
pub(crate) fn prepare(display: OwnedDisplayHandle) {
    let Ok(handle) = display.display_handle() else {
        return;
    };
    let RawDisplayHandle::Wayland(d) = handle.as_raw() else {
        return;
    };
    // SAFETY: Bridge owns the winit display handle and clears the clipboard
    // proxies and queue before dropping that handle. It never disconnects it.
    let backend = unsafe { Backend::from_foreign_display(d.display.as_ptr().cast()) };
    let conn = Connection::from_backend(backend);
    let mut queue = conn.new_event_queue();
    let _registry = conn.display().get_registry(&queue.handle(), ());
    let mut state = State::default();
    let _ = queue.roundtrip(&mut state);
    let _ = queue.flush();
    *CLIP.lock().unwrap() = Some((0, Offer::default()));
    EARLY.set(Some(Bridge(Some((queue, state, display)))));
}
impl Bridge {
    pub fn tick(&mut self, ctx: &Context, frame: &eframe::Frame) {
        if self.0.is_none() {
            let Some(bridge) = EARLY.take() else { return };
            *self = bridge;
        }
        if let Some((queue, state, _)) = &mut self.0 {
            if state.surface == 0
                && let Ok(handle) = frame.window_handle()
                && let RawWindowHandle::Wayland(w) = handle.as_raw()
            {
                state.surface = w.surface.as_ptr() as usize;
            }
            if state.drop_device.is_none()
                && let (Some(m), Some(seat)) = (&state.manager, &state.seat)
            {
                state.drop_device = Some(m.get_data_device(seat, &queue.handle(), ()));
            }
            let _ = queue.dispatch_pending(state);
            state.update(ctx.zoom_factor());
            // Some compositors transfer data to a single selection offer.
            // Keep normal Ctrl+V working when egui received an empty offer.
            if super::paste::requested()
                && ctx.input(|i| {
                    i.focused
                        && !i
                            .events
                            .iter()
                            .any(|e| matches!(e, eframe::egui::Event::Paste(_)))
                })
                && let Some(f) = formats().filter(|f| f.text)
                && let Some(text) = text(f.seq).filter(|s| !s.is_empty())
            {
                ctx.input_mut(|i| {
                    i.events
                        .push(eframe::egui::Event::Paste(text.replace("\r\n", "\n")))
                });
            }
            let _ = queue.flush();
            ctx.request_repaint_after(Duration::from_millis(
                if state.pending.is_some() || state.drag.is_some() || state.device.is_none() {
                    16
                } else {
                    150
                },
            ));
        }
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some((queue, state, display)) = self.0.take() {
            output::clear();
            *CLIP.lock().unwrap() = None;
            drop(state);
            drop(queue);
            drop(display);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uri_lists_keep_local_names_and_reject_mixed_sources() {
        let path = paths(b"# comment\r\nfile:///tmp/first%20file\r\nfile:///tmp/%D0%AF\n").unwrap();
        assert_eq!(
            path,
            [PathBuf::from("/tmp/first file"), PathBuf::from("/tmp/Я")]
        );
        assert!(paths(b"file:///tmp/a\r\nhttps://example.org/a").is_err());
        assert!(paths(b"file://remote/tmp/file").is_err());
        assert!(paths(b"# empty").is_err());
        assert!(matches!(
            paths(&b"file:///tmp/a\n".repeat(11)),
            Err(Error::TooLarge)
        ));
    }
    #[test]
    fn offer_does_not_confuse_uri_or_image_with_plain_text() {
        let mut offer = Offer::default();
        for mime in ["text/uri-list", "image/jpeg", "image/png", "image/webp"] {
            offer.advertise(mime.into());
        }
        assert!(offer.uri && offer.text.is_none());
        assert_eq!(offer.image.as_deref(), Some("image/png"));
        offer.advertise("text/plain;charset=utf-8".into());
        assert!(offer.text.is_some());
    }
    #[test]
    fn slow_drop_cannot_switch_across_destinations() {
        let pos = Pos2::new(10., 10.);
        let zone = Rect::from_min_max(Pos2::ZERO, Pos2::new(100., 100.));
        DRAG.set(Some(FrameDrag {
            pos,
            target: None,
            result: None,
        }));
        assert_eq!(drag(Id::new(1), zone), Some((pos, false)));
        assert!(drag(Id::new(2), zone).is_none());
        DRAG.set(None);
    }
}
