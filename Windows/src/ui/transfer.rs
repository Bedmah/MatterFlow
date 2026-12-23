//! OLE virtual files. Only descriptors and read-only content cross the COM boundary.
use super::{Context, Controller, FileInfo};
use matterflow::api::Api;
use std::{
    fs::File,
    mem::ManuallyDrop,
    os::windows::fs::OpenOptionsExt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::*},
    },
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            Com::*, DataExchange::RegisterClipboardFormatW, Memory::*, Ole::*,
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::{Input::KeyboardAndMouse::ReleaseCapture, Shell::*},
    },
    core::{BOOL, HRESULT, Ref, Result, implement},
};

#[derive(Default)]
pub(crate) struct Transfer(Option<Arc<State>>);
#[derive(Default)]
struct State {
    released: AtomicBool,
    cancel: AtomicBool,
    done: AtomicBool,
    error: AtomicBool,
    input_owner: std::sync::atomic::AtomicU32,
    bytes: AtomicU64,
    total: u64,
    reason: Mutex<Option<super::Error>>,
}
impl State {
    fn detach_input(&self) {
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        let owner = self.input_owner.swap(0, AcqRel);
        if owner != 0 {
            unsafe {
                let _ = AttachThreadInput(GetCurrentThreadId(), owner, false);
            }
        }
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.cancel()
    }
}
impl Transfer {
    pub(super) fn busy_update(&self)->bool { self.0.is_some() }
    pub fn cancel(&mut self) {
        if let Some(v) = self.0.take() {
            v.cancel.store(true, Release)
        }
    }
}
pub fn start(s: &mut Controller, items: Vec<FileInfo>, ctx: &Context) {
    let Some(api) = s.api.clone() else { return };
    if items.is_empty()
        || items.len() > 10
        || s.transfer.0.is_some()
        || items.iter().any(|f| f.id.is_empty() || f.size < 0)
    {
        return;
    }
    let Some(total) = items
        .iter()
        .try_fold(0u64, |sum, f| sum.checked_add(f.size as u64))
    else {
        return;
    };
    let state = Arc::new(State {
        total,
        ..Default::default()
    });
    s.transfer.0 = Some(state.clone());
    let rt = s.rt.clone();
    let ctx = ctx.clone();
    ctx.stop_dragging();
    // The native drag consumes WM_LBUTTONUP, so egui must not retain a held button.
    ctx.input_mut(|input| input.pointer = Default::default());
    // winit captures the button on press. OLE needs to own capture during the drag.
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    let owner = unsafe { GetCurrentThreadId() };
    let _ = unsafe { ReleaseCapture() };
    let result = std::thread::Builder::new()
        .name("file-transfer".into())
        .spawn(move || {
            let result = with_ole(|| {
                let data = Payload::new(api, items, rt, state.clone())?;
                let source: IDropSource = Source(state.clone()).into();
                let object: IDataObject = data.into();
                let mut effect = DROPEFFECT_NONE;
                let worker = unsafe { GetCurrentThreadId() };
                let synced = unsafe { AttachThreadInput(worker, owner, true) }.as_bool();
                if !synced {
                    return Err(E_FAIL.into());
                }
                state.input_owner.store(owner, Release);
                let hr = unsafe { DoDragDrop(&object, &source, DROPEFFECT_COPY, &mut effect) };
                state.detach_input();
                hr.ok()
            });
            if result.is_err() {
                state.error.store(true, Release)
            }
            state.done.store(true, Release);
            ctx.request_repaint();
        });
    if result.is_err() {
        s.transfer.cancel();
        s.error = Some(super::Error::LocalFile)
    }
}
fn with_ole<T>(op: impl FnOnce() -> Result<T>) -> Result<T> {
    unsafe { OleInitialize(None)? };
    let outcome = op();
    unsafe { OleUninitialize() };
    outcome
}
pub fn progress(ctx: &Context, s: &mut Controller) {
    let Some(st) = s.transfer.0.as_ref() else {
        return;
    };
    if st.done.load(Acquire) {
        if st.error.load(Acquire) && !st.cancel.load(Acquire) {
            s.error = Some(
                st.reason
                    .lock()
                    .ok()
                    .and_then(|v| *v)
                    .unwrap_or(super::Error::LocalFile),
            )
        }
        s.transfer.0 = None;
        return;
    }
    if !st.released.load(Acquire) {
        ctx.request_repaint_after(Duration::from_millis(100));
        return;
    }
    use super::*;
    let part = st.bytes.load(Relaxed) as f32 / st.total.max(1) as f32;
    Area::new(Id::new("ole-progress"))
        .order(Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, vec2(0., -22.))
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Скачивание");
                    ui.add(ProgressBar::new(part).desired_width(115.).show_percentage());
                    if ui.button("Отмена").clicked() {
                        st.cancel.store(true, Release)
                    }
                });
            });
        });
    ctx.request_repaint_after(Duration::from_millis(100));
}

#[implement(IDropSource)]
struct Source(Arc<State>);
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, esc: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if esc.as_bool() || keys.0 & 2 != 0 || self.0.cancel.load(Acquire) {
            self.0.cancel.store(true, Release);
            return DRAGDROP_S_CANCEL;
        }
        if keys.0 & 1 == 0 {
            self.0.released.store(true, Release);
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}
#[implement(IDataObject)]
struct Payload {
    api: Api,
    items: Vec<FileInfo>,
    rt: Arc<tokio::runtime::Runtime>,
    state: Arc<State>,
    descriptors: u16,
    contents: u16,
    cache: Vec<Mutex<Option<Arc<Backing>>>>,
}
enum Content{Local(Mutex<File>),Video(Arc<super::video_stream::Buffer>)}
pub(super) fn video_reader(buffer:Arc<super::video_stream::Buffer>)->IStream{
    let size=buffer.size;Reader(Arc::new(Backing{file:Content::Video(buffer),size}),Mutex::new(0)).into()
}
struct Backing {
    file: Content,
    size: u64,
}
impl Payload {
    fn new(
        api: Api,
        items: Vec<FileInfo>,
        rt: Arc<tokio::runtime::Runtime>,
        state: Arc<State>,
    ) -> Result<Self> {
        let descriptors = unsafe { RegisterClipboardFormatW(CFSTR_FILEDESCRIPTORW) } as u16;
        let contents = unsafe { RegisterClipboardFormatW(CFSTR_FILECONTENTS) } as u16;
        if descriptors == 0 || contents == 0 {
            return Err(E_FAIL.into());
        }
        let cache = items.iter().map(|_| Mutex::new(None)).collect();
        Ok(Self {
            api,
            items,
            rt,
            state,
            descriptors,
            contents,
            cache,
        })
    }
    fn format(&self, id: u16, index: i32) -> FORMATETC {
        FORMATETC {
            cfFormat: id,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: index,
            tymed: if id == self.descriptors {
                TYMED_HGLOBAL
            } else {
                TYMED_ISTREAM
            }
            .0 as u32,
            ..Default::default()
        }
    }
    fn descriptor(&self) -> Result<STGMEDIUM> {
        let mut used = std::collections::HashSet::new();
        unsafe {
            let bytes = 4 + self.items.len() * size_of::<FILEDESCRIPTORW>();
            let mem = GlobalAlloc(GHND, bytes)?;
            let ptr = GlobalLock(mem).cast::<u8>();
            if ptr.is_null() {
                let _ = GlobalFree(Some(mem));
                return Err(E_OUTOFMEMORY.into());
            }
            ptr.cast::<u32>().write_unaligned(self.items.len() as u32);
            for (i, f) in self.items.iter().enumerate() {
                let mut name = matterflow::files::safe_name(&f.name);
                let original = name.clone();
                let mut number = 1;
                while !used.insert(name.to_lowercase()) {
                    number += 1;
                    name = if let Some((base, ext)) = original.rsplit_once('.') {
                        format!("{base} ({number}).{ext}")
                    } else {
                        format!("{original} ({number})")
                    };
                }
                let mut utf = [0u16; 260];
                for (dst, src) in utf[..259].iter_mut().zip(name.encode_utf16()) {
                    *dst = src
                }
                let desc = FILEDESCRIPTORW {
                    dwFlags: (FD_UNICODE.0 | FD_FILESIZE.0 | FD_PROGRESSUI.0 | FD_ATTRIBUTES.0)
                        as u32,
                    dwFileAttributes: 128,
                    nFileSizeHigh: ((f.size as u64) >> 32) as u32,
                    nFileSizeLow: f.size as u32,
                    cFileName: utf,
                    ..Default::default()
                };
                ptr.add(4)
                    .cast::<FILEDESCRIPTORW>()
                    .add(i)
                    .write_unaligned(desc);
            }
            let _ = GlobalUnlock(mem);
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: mem },
                ..Default::default()
            })
        }
    }
    fn load(&self, i: usize) -> Result<Arc<Backing>> {
        if self.state.error.load(Acquire)
            || self.state.cancel.load(Acquire)
            || !self.state.released.load(Acquire)
        {
            return Err(E_ABORT.into());
        }
        // Keep the source responsive even if a target reads synchronously for a long time.
        self.state.detach_input();
        let mut cache = self.cache[i].lock().map_err(|_| E_FAIL)?;
        if let Some(data) = cache.as_ref() {
            return Ok(data.clone());
        }
        let info = &self.items[i];
        let path = std::env::temp_dir().join(format!("mf-{:032x}.part", rand::random::<u128>()));
        matterflow::files::local(&path).map_err(|_| E_ACCESSDENIED)?;
        // No pathname is shared. Delete on last handle close, even on cancellation or crash.
        let file = File::options()
            .create_new(true)
            .read(true)
            .write(true)
            .share_mode(0)
            .custom_flags(0x04000000 | 0x100)
            .open(path)
            .map_err(|_| E_ACCESSDENIED)?;
        let mut out = tokio::fs::File::from_std(file);
        let base = self.state.bytes.load(Relaxed);
        self.rt.block_on(async{
 tokio::select!{
 r=self.api.download_into(info,&mut out,|done,_|self.state.bytes.store(base+done,Relaxed))=>r.map_err(|e|{if let Ok(mut reason)=self.state.reason.lock(){*reason=Some(e)} E_FAIL}),
 _=async{while !self.state.cancel.load(Acquire){tokio::time::sleep(Duration::from_millis(100)).await}}=>Err(E_ABORT)
 }
 })?;
        let data = Arc::new(Backing {
            file: Content::Local(Mutex::new(self.rt.block_on(out.into_std()))),
            size: info.size as u64,
        });
        *cache = Some(data.clone());
        Ok(data)
    }
}
impl IDataObject_Impl for Payload_Impl {
    fn QueryGetData(&self, ptr: *const FORMATETC) -> HRESULT {
        let Some(f) = (unsafe { ptr.as_ref() }) else {
            return E_POINTER;
        };
        if f.dwAspect != DVASPECT_CONTENT.0 {
            return DV_E_DVASPECT;
        }
        if f.cfFormat == self.descriptors && f.tymed & 1 != 0 {
            return S_OK;
        }
        if f.cfFormat == self.contents && f.tymed & 4 != 0 {
            if f.lindex >= -1 && f.lindex < self.items.len() as i32 {
                return S_OK;
            }
            return DV_E_LINDEX;
        }
        DV_E_FORMATETC
    }
    fn GetData(&self, ptr: *const FORMATETC) -> Result<STGMEDIUM> {
        self.QueryGetData(ptr).ok()?;
        let format = unsafe { &*ptr };
        if format.cfFormat == self.descriptors {
            return self.descriptor();
        }
        let index = usize::try_from(format.lindex).map_err(|_| DV_E_LINDEX)?;
        let data = self.load(index).inspect_err(|_| {
            if self.state.released.load(Acquire) {
                self.state.error.store(true, Release)
            }
        })?;
        let stream: IStream = Reader(data, Mutex::new(0)).into();
        Ok(STGMEDIUM {
            tymed: TYMED_ISTREAM.0 as u32,
            u: STGMEDIUM_0 {
                pstm: ManuallyDrop::new(Some(stream)),
            },
            ..Default::default()
        })
    }
    fn EnumFormatEtc(&self, d: u32) -> Result<IEnumFORMATETC> {
        if d != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        unsafe {
            SHCreateStdEnumFmtEtc(&[
                self.format(self.descriptors, -1),
                self.format(self.contents, 0),
            ])
        }
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}
#[implement(IStream)]
struct Reader(Arc<Backing>, Mutex<u64>);
impl ISequentialStream_Impl for Reader_Impl {
    fn Read(&self, buf: *mut std::ffi::c_void, cb: u32, n: *mut u32) -> HRESULT {
        use std::io::{Read, Seek, SeekFrom};
        if !n.is_null() {
            unsafe { *n = 0 }
        }
        if cb == 0 {
            return S_OK;
        }
        if buf.is_null() {
            return E_POINTER;
        }
        let Ok(mut pos) = self.1.lock() else {
            return E_FAIL;
        };
        let len = (cb as u64).min(self.0.size.saturating_sub(*pos)) as usize;
        if len == 0 {
            return S_FALSE;
        }
        let slice = unsafe { std::slice::from_raw_parts_mut(buf.cast::<u8>(), len) };
        let ok=match &self.0.file{
            Content::Local(f)=>f.lock().is_ok_and(|mut file|file.seek(SeekFrom::Start(*pos)).and_then(|_|file.read_exact(slice)).is_ok()),
            Content::Video(buffer)=>buffer.read_at(*pos,slice),
        };
        if !ok{return STG_E_READFAULT;}
        *pos += len as u64;
        if !n.is_null() {
            unsafe { *n = len as u32 }
        }
        if len == cb as usize { S_OK } else { S_FALSE }
    }
    fn Write(&self, _: *const std::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}
impl IStream_Impl for Reader_Impl {
    fn Seek(&self, delta: i64, origin: STREAM_SEEK, out: *mut u64) -> Result<()> {
        let mut pos = self.1.lock().map_err(|_| E_FAIL)?;
        let base = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *pos,
            STREAM_SEEK_END => self.0.size,
            _ => return Err(E_INVALIDARG.into()),
        };
        *pos = base.checked_add_signed(delta).ok_or(E_INVALIDARG)?;
        if !out.is_null() {
            unsafe { *out = *pos }
        }
        Ok(())
    }
    fn Stat(&self, p: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if p.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            p.write(STATSTG {
                cbSize: self.0.size,
                r#type: STGTY_STREAM.0 as u32,
                ..Default::default()
            })
        }
        Ok(())
    }
    fn Clone(&self) -> Result<IStream> {
        Ok(Reader(
            self.0.clone(),
            Mutex::new(*self.1.lock().map_err(|_| E_FAIL)?),
        )
        .into())
    }
    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn CopyTo(
        &self,
        target: Ref<IStream>,
        length: u64,
        read: *mut u64,
        written: *mut u64,
    ) -> Result<()> {
        let target = target.ok()?;
        let mut block = vec![0u8; 65536];
        let mut total = 0u64;
        if !read.is_null() {
            unsafe { *read = 0 }
        }
        if !written.is_null() {
            unsafe { *written = 0 }
        }
        while total < length {
            let mut count = 0;
            let mut saved = 0;
            self.Read(
                block.as_mut_ptr().cast(),
                (length - total).min(block.len() as u64) as u32,
                &mut count,
            )
            .ok()?;
            if count == 0 {
                break;
            }
            if !read.is_null() {
                unsafe { *read = total + count as u64 }
            }
            unsafe { target.Write(block.as_ptr().cast(), count, Some(&mut saved)) }.ok()?;
            total += saved as u64;
            if !written.is_null() {
                unsafe { *written = total }
            }
            if count != saved {
                return Err(STG_E_WRITEFAULT.into());
            }
        }
        Ok(())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }
    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

// winit's Windows IDropTarget emits paths, but no pointer events during DragOver.
pub fn incoming(ctx: &Context, s: &mut Controller, slot: &str, zone: super::Rect) {
    use super::*;
    let id = Id::new(("file-target", ctx.viewport_id(), s.serial_session, slot));
    let (hover, drop, origin) = ctx.input(|i| {
        (
            !i.raw.hovered_files.is_empty(),
            !i.raw.dropped_files.is_empty(),
            i.viewport().inner_rect.map(|r| r.min),
        )
    });
    if !hover && !drop {
        return;
    }
    let mut pt = POINT::default();
    let cursor = if let Some(origin) = origin
        && unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt) }.is_ok()
    {
        Pos2::ZERO + vec2(pt.x as f32, pt.y as f32) / ctx.pixels_per_point() - origin.to_vec2()
    } else if let Some(pos) = ctx.pointer_latest_pos() {
        pos
    } else {
        return;
    };
    let active = zone.contains(cursor);
    let enabled = s.chat.extra.cfg["EnableFileAttachments"] != false
        && s.chat.extra.cfg["EnableFileAttachments"] != "false"
        && !s.chat.outbox.contains_key(slot);
    if active && drop {
        let files = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if !enabled {
            s.error = Some(super::Error::Forbidden);
            return;
        }
        for f in files.into_iter().take(11) {
            if let Some(path) = f.path {
                s.attach_to(slot.to_owned(), path)
            }
        }
        return;
    }
    if !hover {
        return;
    }
    ctx.request_repaint_after(Duration::from_millis(32));
    let t = motion::level(ctx, id, active, false);
    if !active || zone.width() < 80. || zone.height() < 45. {
        return;
    }
    let p = ctx
        .layer_painter(LayerId::new(Order::Foreground, id))
        .with_clip_rect(zone);
    let card = zone.shrink(8. + (1. - t) * 5.);
    let color = if enabled { acc_color() } else { bad_color() };
    p.rect_filled(card, 14, surface_color().gamma_multiply(0.82 + t * 0.13));
    p.rect_stroke(card, 14, Stroke::new(1.7_f32, color), StrokeKind::Inside);
    let center = card.center();
    let text = if enabled {
        "Перетащите файлы сюда"
    } else {
        "Прикрепление недоступно"
    };
    if card.height() > 108. {
        mark_on_layer(&p, center - vec2(0., 27.), color);
    }
    let galley = p.layout(
        text.into(),
        semibold(16.),
        txt_color(),
        (card.width() - 12.).max(1.),
    );
    let off = if card.height() > 108. { 10. } else { 0. };
    let at = center + vec2(0., off) - galley.size() * 0.5;
    let bottom = at.y + galley.size().y;
    p.galley(at, galley, txt_color());
    if enabled && card.height() > 160. && card.width() > 240. {
        p.text(
            pos2(center.x, bottom + 9.),
            Align2::CENTER_TOP,
            "Добавятся к черновику",
            font(13.),
            dim_color(),
        );
    }
}
fn mark_on_layer(p: &super::Painter, c: super::Pos2, color: super::Color32) {
    use super::*;
    let line = Stroke::new(2_f32, color);
    let xy = |x, y| c + vec2(x, y);
    p.line_segment([xy(0., -13.), xy(0., 5.)], line);
    p.add(Shape::line(
        vec![xy(-7., -6.), xy(0., -13.), xy(7., -6.)],
        line,
    ));
    p.add(Shape::line(
        vec![
            xy(-13., 4.),
            xy(-13., 10.),
            xy(-11., 12.),
            xy(11., 12.),
            xy(13., 10.),
            xy(13., 4.),
        ],
        line,
    ));
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, Write};
    use windows::core::HSTRING;
    fn fake() -> (Api, std::net::TcpListener) {
        let sock = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        (
            Api::new(&format!("http://{}", sock.local_addr().unwrap())).unwrap(),
            sock,
        )
    }
    fn info(size: i64) -> FileInfo {
        FileInfo {
            size,
            id: "p".repeat(26),
            name: "Отчёт за июнь.txt".into(),
            ..Default::default()
        }
    }
    #[test]
    fn cancel_no_get_no_url() {
        with_ole(|| {
            let state = Arc::new(State::default());
            let (api, sock) = fake();
            let data = Payload::new(
                api,
                vec![info(16)],
                Arc::new(tokio::runtime::Runtime::new().unwrap()),
                state.clone(),
            )?;
            let content = data.format(data.contents, 0);
            let source: IDropSource = Source(state).into();
            let obj: IDataObject = data.into();
            assert!(unsafe { obj.GetData(&content) }.is_err());
            assert_eq!(
                unsafe { source.QueryContinueDrag(true, MODIFIERKEYS_FLAGS(1)) },
                DRAGDROP_S_CANCEL
            );
            assert!(unsafe { obj.GetData(&content) }.is_err());
            assert!(
                unsafe {
                    obj.QueryGetData(&FORMATETC {
                        cfFormat: 13,
                        ..Default::default()
                    })
                }
                .is_err()
            );
            sock.set_nonblocking(true).unwrap();
            assert!(sock.accept().is_err());
            Ok(())
        })
        .unwrap();
    }
    #[test]
    #[ignore = "uses the Windows Shell folder drop target with disposable local data"]
    fn explorer_folder_copy() {
        with_ole(|| {
            let state = Arc::new(State::default());
            let (api, sock) = fake();
            let bytes = 20 * 1024 * 1024;
            let server = std::thread::spawn(move || {
                for size in [bytes, 37] {
                    let (mut client, _) = sock.accept().unwrap();
                    let mut input = std::io::BufReader::new(&client);
                    let mut line = String::new();
                    input.read_line(&mut line).unwrap();
                    assert!(line.starts_with(&format!("GET /api/v4/files/{} ", "p".repeat(26))));
                    loop {
                        line.clear();
                        input.read_line(&mut line).unwrap();
                        if line.trim().is_empty() {
                            break;
                        }
                    }
                    write!(
                        client,
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n"
                    )
                    .unwrap();
                    client.write_all(&vec![65; size]).unwrap();
                }
            });
            let payload = Payload::new(
                api,
                vec![info(bytes as i64), info(37)],
                Arc::new(tokio::runtime::Runtime::new().unwrap()),
                state.clone(),
            )?;
            let obj: IDataObject = payload.into();
            let base =
                std::env::temp_dir().join(format!("mf-shell-{:032x}", rand::random::<u128>()));
            std::fs::create_dir(&base).unwrap();
            unsafe {
                let item: IShellItem =
                    SHCreateItemFromParsingName(&HSTRING::from(base.as_os_str()), None)?;
                let target: IDropTarget = item.BindToHandler(None, &BHID_SFUIObject)?;
                let mut effect = DROPEFFECT_COPY;
                target.DragEnter(&obj, MODIFIERKEYS_FLAGS(1), POINTL::default(), &mut effect)?;
                assert_eq!(effect.0, 1);
                assert_eq!(state.bytes.load(Relaxed), 0);
                state.released.store(true, Release);
                target.Drop(&obj, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect)?;
            }
            assert_eq!(state.bytes.load(Relaxed), bytes as u64 + 37);
            server.join().unwrap();
            for (name, len) in [("Отчёт за июнь.txt", bytes), ("Отчёт за июнь (2).txt", 37)]
            {
                let p = base.join(name);
                let data = std::fs::read(&p).unwrap();
                assert_eq!(data.len(), len);
                assert!(data.iter().all(|v| *v == 65));
                std::fs::remove_file(p).unwrap();
            }
            std::fs::remove_dir(base).unwrap();
            Ok(())
        })
        .unwrap();
    }
}

// A fast Windows drag can move outside the item before egui hit-tests the frame.
// Arm only on a press inside the clipped file, never on a text selection crossing it.
pub fn begins(response: &super::Response, rect: super::Rect) -> bool {
    use super::*;
    let ctx = &response.ctx;
    let key = response.id.with("file-grip");
    let (pressed, down, origin, latest) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.latest_pos(),
        )
    });
    if !down {
        return false;
    }
    let Some((origin, latest)) = origin.zip(latest) else {
        return false;
    };
    if pressed {
        let ok = response.enabled()
            && rect.intersect(response.interact_rect).contains(origin)
            && ctx.layer_id_at(origin) == Some(response.layer_id)
            && !Popup::is_any_open(ctx);
        ctx.data_mut(|d| d.insert_temp(key, (origin, ok)));
    }
    if origin.distance(latest) < 6. {
        return false;
    }
    ctx.data_mut(|d| d.remove_temp::<(Pos2, bool)>(key) == Some((origin, true)))
        || response.drag_started_by(PointerButton::Primary)
}
#[test]
fn inbound_multiple_files_thread_preserves_text() {
    use super::*;
    for kind in ["D", "G", "P", "O"] {
        let ctx = Context::default();
        let mut s = Controller::new(ctx.clone(), false);
        s.chat.current = "abc".into();
        s.chat.channels.push(Channel {
            id: "abc".into(),
            kind: kind.into(),
            ..Default::default()
        });
        s.chat.panel = Panel::Thread("reply".into());
        s.chat.results.push(Post {
            id: "reply".into(),
            channel_id: "abc".into(),
            ..Default::default()
        });
        for slot in ["abc", "abc:reply"] {
            *s.chat.drafts.text(slot) = "Текст".into();
            let mut raw = RawInput::default();
            raw.events.push(Event::PointerMoved(pos2(40., 45.)));
            for name in ["Отчёт.txt", "Рисунок.png", "Отчёт.txt"] {
                raw.dropped_files.push(egui::DroppedFile {
                    path: Some(std::env::temp_dir().join(name)),
                    ..Default::default()
                });
            }
            let _ = ctx.run(raw, |ctx| {
                incoming(
                    ctx,
                    &mut s,
                    slot,
                    Rect::from_min_size(Pos2::ZERO, vec2(80., 90.)),
                )
            });
            assert_eq!(s.chat.attached[slot].len(), 2);
            assert_eq!(s.chat.drafts.text(slot), "Текст");
            assert!(s.chat.outbox.is_empty());
        }
    }
}
