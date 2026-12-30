use super::*;
use matterflow::api::Result;
use std::path::PathBuf;

unsafe extern "C" {
    fn mf_seq() -> u32;
    fn mf_has_text() -> bool;
    fn mf_kind() -> i32;
    fn mf_paste(clear: bool) -> bool;
}
pub fn clipboard_sequence() -> u32 {
    unsafe { mf_seq() }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum Kind {
    Text,
    Attachment,
}

// A copied table or formatted text may also expose an image. Cmd+V follows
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
pub(super) fn text_available() -> bool {
    unsafe { mf_has_text() }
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
fn accepts_attachment(events: &[Event]) -> bool {
    !events.iter().any(|e| matches!(e, Event::Paste(text) if !text.is_empty()))
}
pub(super) fn take(ui: &Ui, focus: bool) -> bool {
    if !focus || !ui.input(|i| i.focused) {
        return false;
    }
    if (unsafe { mf_paste(true) }
        || ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Paste(_)))))
        && ui.input(|i| accepts_attachment(&i.events))
        && primary(text_available(),binary(),false) == Some(Kind::Attachment)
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paste_formats_and_plain_text_shortcut() {
        for plain in [false, true] {
            assert_eq!(primary(false, false, plain), None);
            assert_eq!(primary(true, false, plain), Some(Kind::Text));
            assert_eq!(primary(true, true, plain), Some(Kind::Text));
        }
        // Finder files, PNG and TIFF alone take the attachment route.
        assert_eq!(primary(false, true, false), Some(Kind::Attachment));
        assert_eq!(primary(false, true, true), None);
    }
    #[test]
    fn mixed_paste_keeps_all_unicode_events() {
        let events = [
            Event::Paste("таблица\t🙂\n".into()),
            Event::Paste(" ".into()),
        ];
        assert!(!accepts_attachment(&events));
        assert!(!accepts_attachment(&events[1..]));
        assert!(accepts_attachment(&[]));
    }
    #[test]
    fn text_reaches_focused_editor() {
        let ctx = Context::default();
        let id = Id::new("paste-test");
        let mut draft = String::new();
        let input = RawInput {
            focused: true,
            events: vec![Event::Paste("Отчёт\t42".into()), Event::Paste(" 🙂".into())],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.memory_mut(|m| m.request_focus(id));
                assert!(!take(ui, false));
                assert!(!take(ui, true));
                ui.add(TextEdit::multiline(&mut draft).id(id));
            });
        });
        assert_eq!(draft, "Отчёт\t42 🙂");
    }
}
