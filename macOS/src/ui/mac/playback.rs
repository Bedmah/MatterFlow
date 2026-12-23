use super::video_stream::Buffer;
use eframe::egui::{ColorImage, Context};
use std::{
    ffi::{CString, c_char, c_void},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
#[derive(Default)]
pub(super) struct Output {
    pub frame: Option<ColorImage>,
    pub position: f64,
    pub duration: f64,
    pub ended: bool,
    pub failed: bool,
    pub issue: Option<matterflow::api::Error>,
}
pub(super) type Shared = Arc<Mutex<Output>>;
pub(super) enum Command {
    Play(bool),
    Seek(f64),
    Mute(bool),
}
type Handle = *mut c_void;
unsafe extern "C" {
    fn mf_movie(src: *const c_void, size: u64, mime: *const c_char, preview: bool) -> Handle;
    fn mf_control(h: Handle, cmd: i32, value: f64);
    fn mf_frame(h: Handle, buf: *mut u8, dims: *mut i32, times: *mut f64) -> i32;
    fn mf_close(h: Handle);
    fn mf_poster(path: *const c_char, buf: *mut u8, dims: *mut i32) -> bool;
}
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_read(src: *const Buffer, offset: u64, buf: *mut u8, len: usize) -> bool {
    unsafe { (&*src).read_at(offset, std::slice::from_raw_parts_mut(buf, len)) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_release(src: *const Buffer) {
    unsafe { drop(Arc::from_raw(src)) }
}
pub(super) fn poster(path: &std::path::Path) -> Option<ColorImage> {
    let path = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let mut pixels = vec![0; 256 * 256 * 4];
    let mut d = [0; 2];
    if !unsafe { mf_poster(path.as_ptr(), pixels.as_mut_ptr(), d.as_mut_ptr()) } {
        return None;
    }
    Some(image(&pixels, d))
}
fn image(pixels: &[u8], d: [i32; 2]) -> ColorImage {
    let [w, h] = d.map(|n| n as usize);
    ColorImage::from_rgba_unmultiplied([w, h], &pixels[..w * h * 4])
}
struct Player(Handle);
impl Drop for Player {
    fn drop(&mut self) {
        unsafe { mf_close(self.0) }
    }
}
pub(super) fn play(
    source: Arc<Buffer>,
    mime: &str,
    preview: bool,
    rx: mpsc::Receiver<Command>,
    output: Shared,
    ctx: &Context,
) -> Result<(), ()> {
    let mime = CString::new(mime).map_err(|_| ())?;
    let size = source.size;
    let player =
        Player(unsafe { mf_movie(Arc::into_raw(source).cast(), size, mime.as_ptr(), preview) });
    let mut pixels = vec![0; 1920 * 1920 * 4];
    let mut d = [0; 2];
    let mut times = [0.; 2];
    let mut poster = preview;
    loop {
        match rx.recv_timeout(Duration::from_millis(32)) {
            Ok(Command::Play(on)) => unsafe {
                if on && poster {
                    poster = false;
                    mf_control(player.0, 2, 0.)
                }
                mf_control(player.0, 0, on as i32 as f64)
            },
            Ok(Command::Seek(t)) => unsafe { mf_control(player.0, 1, t) },
            Ok(Command::Mute(v)) => unsafe { mf_control(player.0, 2, v as i32 as f64) },
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            _ => {}
        }
        let result = unsafe {
            mf_frame(
                player.0,
                pixels.as_mut_ptr(),
                d.as_mut_ptr(),
                times.as_mut_ptr(),
            )
        };
        if result < 0 {
            return Err(());
        }
        if result == 0 {
            continue;
        }
        let mut out = output.lock().unwrap();
        if result == 2 {
            out.ended = true;
        } else {
            out.frame = Some(image(&pixels, d));
            if poster {
                unsafe { mf_control(player.0, 0, 0.) }
            }
        }
        out.position = times[0];
        out.duration = times[1];
        ctx.request_repaint();
    }
}
