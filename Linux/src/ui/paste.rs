//! winit converts only nonempty Unicode text into an egui Paste event.
//! Keep a one-shot intent for binary paste in the focused native composer.
use super::*;
use matterflow::api::Result;
use std::path::PathBuf;
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum Kind {
    Text,
    Attachment,
}

// A copied table or formatted text may also expose an image. Ctrl+V follows
// the text selection. The attachment remains available as a separate action.
pub(super) fn primary(text: bool, attachment: bool, text_only: bool) -> Option<Kind> {
    if text {
        Some(Kind::Text)
    } else if attachment && !text_only {
        Some(Kind::Attachment)
    } else {
        None
    }
}

thread_local! {static REQUEST:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub fn clear() {
    REQUEST.set(false)
}
pub fn request() {
    REQUEST.set(true)
}
pub(super) fn requested() -> bool {
    REQUEST.get()
}
pub(super) fn take(ui: &Ui, focus: bool) -> bool {
    focus
        && REQUEST.take()
        && ui.input(|i| i.focused && !i.events.iter().any(|e| matches!(e, Event::Paste(_))))
        && !text_available()
        && binary()
}
pub(super) fn read_text() -> Option<String> {
    if let Some(f) = wayland::formats() {
        return wayland::text(f.seq);
    }
    arboard::Clipboard::new().ok()?.get_text().ok()
}
pub(super) fn text_available() -> bool {
    if let Some(f) = wayland::formats() {
        return f.text;
    }
    arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .is_ok_and(|s| !s.is_empty())
}
pub(super) fn files_available() -> bool {
    if let Some(f) = wayland::formats() {
        return f.files;
    }
    arboard::Clipboard::new()
        .and_then(|mut c| c.get().file_list())
        .is_ok_and(|s| !s.is_empty())
}
pub(super) fn binary() -> bool {
    if let Some(f) = wayland::formats() {
        return f.files || f.image;
    }
    files_available()
        || arboard::Clipboard::new()
            .and_then(|mut c| c.get_image())
            .is_ok()
}
pub fn clipboard_sequence() -> u32 {
    wayland::formats().map_or_else(|| REQUEST.get() as u32, |f| f.seq)
}
fn clipboard_image(seq: u32) -> Result<image::RgbaImage> {
    if wayland::active() {
        return wayland::image(seq);
    }
    let im = arboard::Clipboard::new()
        .and_then(|mut c| c.get_image())
        .map_err(|_| Error::LocalFile)?;
    if im.width.saturating_mul(im.height) > 32000000 {
        return Err(Error::TooLarge);
    }
    image::RgbaImage::from_raw(im.width as u32, im.height as u32, im.bytes.into_owned())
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
    if files_available() {
        let files = if wayland::active() {
            wayland::files(seq)?
        } else {
            let mut cb = arboard::Clipboard::new().map_err(|_| Error::LocalFile)?;
            cb.get().file_list().map_err(|_| Error::LocalFile)?
        };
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
