//! winit converts only nonempty Unicode text into an egui Paste event.
//! Keep a one-shot intent for binary paste in the focused native composer.
use super::*;
use matterflow::api::Result;
use std::path::PathBuf;
use std::time::Instant;
#[link(name = "user32")]
unsafe extern "system" {
    fn GetClipboardSequenceNumber() -> u32;
    fn IsClipboardFormatAvailable(format: u32) -> i32;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}
thread_local! {static REQUEST:std::cell::Cell<Option<(Instant,u32,isize)>>=const{std::cell::Cell::new(None)};}
pub fn clipboard_sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
pub(super) fn files_available() -> bool {
    unsafe { IsClipboardFormatAvailable(15) != 0 }
}
pub(super) fn binary() -> bool {
    static PNG: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let png = *PNG.get_or_init(|| unsafe { RegisterClipboardFormatW([80, 78, 71, 0].as_ptr()) });
    [15, 17, 8, 2, png]
        .into_iter()
        .any(|f| f != 0 && unsafe { IsClipboardFormatAvailable(f) != 0 })
}
pub fn paste_hook() -> eframe::EventLoopBuilderHook {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU},
        WindowsAndMessaging::*,
    };
    use winit::platform::windows::EventLoopBuilderExtWindows;
    Box::new(|event_loop| {
        event_loop.with_msg_hook(|raw| {
            let msg = unsafe { &*raw.cast::<MSG>() };
            if msg.message == WM_KEYDOWN
                && msg.wParam == 0x56
                && msg.lParam & (1 << 30) == 0
                && unsafe {
                    GetKeyState(VK_CONTROL as i32) < 0
                        && GetKeyState(VK_MENU as i32) >= 0
                        && msg.hwnd == GetForegroundWindow()
                }
                && binary()
            {
                REQUEST.set(Some((
                    Instant::now(),
                    clipboard_sequence(),
                    msg.hwnd as isize,
                )));
            }
            false
        });
    })
}
pub(super) fn requested() -> bool {
    REQUEST.get().is_some_and(|(t, seq, w)| {
        t.elapsed().as_millis() < 350
            && seq == clipboard_sequence()
            && unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as isize == w
            }
    })
}
pub(super) fn take(ui: &Ui, focus: bool) -> bool {
    if !ui.input(|i| i.focused) {
        return false;
    }
    let actual = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Paste(_))));
    if !focus {
        return false;
    }
    let hook = REQUEST.take().is_some_and(|(t, seq, w)| {
        t.elapsed().as_millis() < 350
            && seq == clipboard_sequence()
            && unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as isize == w
            }
    });
    if (actual || hook) && binary() {
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Paste(_))));
        return true;
    }
    false
}
// Bound input before decoding. Windows synthesizes CF_DIB from a CF_BITMAP.
#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(hwnd: isize) -> i32;
    fn CloseClipboard() -> i32;
    fn GetClipboardData(fmt: u32) -> isize;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalLock(h: isize) -> *const u8;
    fn GlobalSize(h: isize) -> usize;
    fn GlobalUnlock(h: isize) -> i32;
}
fn clipboard_image(seq: u32) -> Result<image::RgbaImage> {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    let png = unsafe { RegisterClipboardFormatW([80, 78, 71, 0].as_ptr()) };
    let mut tries = 0;
    while unsafe { OpenClipboard(0) } == 0 {
        if tries >= 4 {
            return Err(Error::LocalFile);
        }
        tries += 1;
        std::thread::sleep(Duration::from_millis(12));
    }
    let guard = Guard;
    if seq != clipboard_sequence() {
        return Err(Error::LocalFile);
    }
    let mut raw = None;
    for fmt in [png, 17, 8] {
        if fmt == 0 {
            continue;
        }
        // SAFETY: GlobalLock pins a clipboard-owned HGLOBAL until GlobalUnlock.
        // Copy only its reported length and release the clipboard before decoding.
        unsafe {
            let handle = GetClipboardData(fmt);
            if handle == 0 {
                continue;
            }
            let size = GlobalSize(handle);
            if size > 150_000_000 {
                return Err(Error::TooLarge);
            }
            if size < 16 {
                continue;
            }
            let data = GlobalLock(handle);
            if data.is_null() {
                continue;
            }
            let bytes = std::slice::from_raw_parts(data, size).to_vec();
            GlobalUnlock(handle);
            raw = Some((fmt, bytes));
            break;
        }
    }
    drop(guard);
    let (fmt, bytes) = raw.ok_or(Error::LocalFile)?;
    if fmt != png {
        return dib(&bytes);
    }
    let mut decoder =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png);
    let (w, h) =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png)
            .into_dimensions()
            .map_err(|_| Error::LocalFile)?;
    if w.saturating_mul(h) > 36_000_000 {
        return Err(Error::TooLarge);
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    decoder.limits(limits);
    Ok(decoder.decode().map_err(|_| Error::LocalFile)?.into_rgba8())
}
fn dib(b: &[u8]) -> Result<image::RgbaImage> {
    if b.len() < 40 {
        return Err(Error::LocalFile);
    }
    let get = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let (header, w, h, format) = (get(0) as usize, get(4), get(8) as i32, get(16));
    let bpp = (get(12) >> 16) as usize;
    if ![40, 52, 56, 108, 124].contains(&header)
        || header > b.len()
        || !matches!(bpp, 24 | 32)
        || get(12) & 65535 != 1
        || !matches!(format, 0 | 3)
    {
        return Err(Error::LocalFile);
    }
    let rows = h.unsigned_abs();
    if w == 0 || rows == 0 || w.saturating_mul(rows) > 36_000_000 {
        return Err(Error::TooLarge);
    }
    if format == 3 && (b.len() < 52 || [get(40), get(44), get(48)] != [0xff0000, 0xff00, 0xff]) {
        return Err(Error::LocalFile);
    }
    let start = header + if header == 40 && format == 3 { 12 } else { 0 } + get(32) as usize * 4;
    let stride = (w as usize * bpp).div_ceil(32) * 4;
    if start + stride * rows as usize > b.len() {
        return Err(Error::LocalFile);
    }
    let alpha = bpp == 32 && header >= 56 && get(52) == 0xff000000;
    Ok(image::RgbaImage::from_fn(w, rows, |x, y| {
        let offset = start
            + (if h < 0 { y } else { rows - 1 - y }) as usize * stride
            + x as usize * (bpp / 8);
        let p = &b[offset..];
        image::Rgba([p[2], p[1], p[0], if alpha { p[3] } else { 255 }])
    }))
}
pub enum Pasted {
    Files(Vec<PathBuf>),
    Image(Vec<u8>),
}
pub fn read_paste(seq: u32) -> Result<Pasted> {
    if seq != clipboard_sequence() {
        return Err(Error::LocalFile);
    }
    let mut cb = arboard::Clipboard::new().map_err(|_| Error::LocalFile)?;
    if files_available() {
        let files = cb.get().file_list().map_err(|_| Error::LocalFile)?;
        if files.is_empty() || seq != clipboard_sequence() {
            return Err(Error::LocalFile);
        }
        if files.len() > 10 {
            return Err(Error::TooLarge);
        }
        for path in &files {
            matterflow::files::local(path)?;
            if !path
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
            {
                return Err(Error::LocalFile);
            }
        }
        Ok(Pasted::Files(files))
    } else {
        drop(cb);
        let img = clipboard_image(seq)?;
        if seq != clipboard_sequence() {
            return Err(Error::LocalFile);
        }

        let mut bytes = Vec::new();
        use image::ImageEncoder;
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                img.as_raw(),
                img.width(),
                img.height(),
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|_| Error::LocalFile)?;
        Ok(Pasted::Image(bytes))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn win_dib_rows_padding_and_limit() {
        let mut b = [0u8; 48];
        b[0] = 40;
        b[4] = 1;
        b[8] = 2;
        b[12] = 1;
        b[14] = 24;
        b[40] = 13;
        b[46] = 73;
        let r = dib(&b).unwrap();
        assert_eq!(r[(0, 0)].0, [73, 0, 0, 255]);
        assert_eq!(r[(0, 1)].0, [0, 0, 13, 255]);
        assert!(dib(&b[..47]).is_err());
        b[7] = 19;
        assert!(dib(&b).is_err());
    }
}
