use super::*;
use matterflow::api::Result;
use std::path::PathBuf;

unsafe extern "C" {
    fn mf_seq() -> u32;
    fn mf_kind() -> i32;
    fn mf_paste(clear: bool) -> bool;
}
pub fn clipboard_sequence() -> u32 {
    unsafe { mf_seq() }
}
pub(super) fn files_available() -> bool {
    unsafe { mf_kind() == 1 }
}
pub(super) fn binary() -> bool {
    unsafe { mf_kind() != 0 }
}
pub fn paste_hook() -> eframe::EventLoopBuilderHook {
    Box::new(|_| {})
}
pub(super) fn requested() -> bool {
    unsafe { mf_paste(false) }
}
pub(super) fn take(ui: &Ui, focus: bool) -> bool {
    if !focus || !ui.input(|i| i.focused) {
        return false;
    }
    if (unsafe { mf_paste(true) }
        || ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Paste(_)))))
        && binary()
    {
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Paste(_))));
        true
    } else {
        false
    }
}
fn clipboard_image(_seq: u32) -> Result<image::RgbaImage> {
    let img = arboard::Clipboard::new()
        .and_then(|mut c| c.get_image())
        .map_err(|_| Error::LocalFile)?;
    if img.width.saturating_mul(img.height) > 36_000_000 {
        return Err(Error::TooLarge);
    }
    image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())
        .ok_or(Error::LocalFile)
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
