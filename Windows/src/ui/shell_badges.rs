//! Windows shell badges. The taskbar owns its copy. Keep the notification
//! icon alive until Explorer accepts a replacement or the icon is removed.
use super::*;
use ab_glyph::{Font, FontArc, ScaleFont, point};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
use windows::core::PCWSTR;

#[derive(Default)]
pub(super) struct Badges {
    original: HICON,
    tray: Option<BalloonIcon>,
    applied: Option<i64>,
    overlay: Option<i64>,
    retry: Option<Instant>,
}

fn badge_text(n: i64) -> String {
    match n {
        ..=-1 => "".into(),
        100.. => "99+".into(),
        _ => n.to_string(),
    }
}

fn picture(n: i64, tray: bool) -> Vec<u8> {
    let mut rgba = if tray {
        crate::mark::rgba(48)
    } else {
        vec![0; 48 * 48 * 4]
    };
    let dot = n < 0;
    let (cx, cy, radius) = match (tray, dot) {
        (true, true) => (37., 37., 10.),
        (true, false) => (29., 29., 19.),
        (false, true) => (24., 24., 16.),
        (false, false) => (24., 24., 23.),
    };
    for y in 0..48 {
        for x in 0..48 {
            let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let at = (y * 48 + x) * 4;
            if d < radius + 0.5 {
                let alpha = ((radius + 0.5 - d).min(1.) * 255.) as u8;
                rgba[at..at + 4].copy_from_slice(&[199, 45, 73, alpha]);
            } else if tray && d < radius + 2. {
                rgba[at..at + 4].copy_from_slice(&[25, 36, 53, 255]);
            }
        }
    }
    let text = badge_text(n);
    if text.is_empty() {
        return rgba;
    }
    static FONT: std::sync::OnceLock<Option<FontArc>> = std::sync::OnceLock::new();
    let font = FONT.get_or_init(|| {
        let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
        ["segoeuib.ttf", "seguisb.ttf", "arialbd.ttf"]
            .into_iter()
            .find_map(|file| FontArc::try_from_vec(std::fs::read(dir.join(file)).ok()?).ok())
    });
    let Some(font) = font else { return rgba };
    let size = radius
        * match text.len() {
            1 => 1.90,
            2 => 1.53,
            _ => 1.12,
        };
    let scaled = font.as_scaled(size);
    let mut pen = 0.;
    let glyphs: Vec<_> = text
        .chars()
        .filter_map(|ch| {
            let mut g = scaled.scaled_glyph(ch);
            g.position = point(pen, 0.);
            pen += scaled.h_advance(g.id);
            font.outline_glyph(g)
        })
        .collect();
    let mut bounds = Rect::NOTHING;
    for glyph in &glyphs {
        let b = glyph.px_bounds();
        bounds = bounds.union(Rect::from_min_max(
            pos2(b.min.x, b.min.y),
            pos2(b.max.x, b.max.y),
        ));
    }
    for glyph in glyphs {
        let b = glyph.px_bounds();
        let dx = (cx - bounds.center().x + b.min.x).round() as i32;
        let dy = (cy - bounds.center().y + b.min.y).round() as i32;
        glyph.draw(|x, y, v| {
            let (x, y) = (x as i32 + dx, y as i32 + dy);
            if (0..48).contains(&x) && (0..48).contains(&y) {
                let at = ((y * 48 + x) * 4) as usize;
                for ch in &mut rgba[at..at + 3] {
                    *ch = (*ch as f32 + (255. - *ch as f32) * v).round() as u8;
                }
            }
        });
    }
    rgba
}

fn icon(n: i64, tray: bool) -> Option<BalloonIcon> {
    let mut pixels = picture(n, tray);
    let mut mask = [0u8; 288];
    for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
        p.swap(0, 2);
        if p[3] == 0 {
            mask[i / 8] |= 128 >> (i % 8);
        }
        let a = u16::from(p[3]);
        for v in &mut p[..3] {
            *v = ((u16::from(*v) * a + 127) / 255) as u8;
        }
    }
    let h = unsafe {
        CreateIcon(
            GetModuleHandleW(std::ptr::null()),
            48,
            48,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr(),
        )
    };
    (!h.is_null()).then(|| BalloonIcon(h))
}

fn overlay(hwnd: HWND, n: i64) -> bool {
    use windows::Win32::{Foundation::HWND as Handle, UI::WindowsAndMessaging::HICON as Icon};
    let image = if n != 0 {
        let Some(i) = icon(n, false) else {
            return false;
        };
        Some(i)
    } else {
        None
    };
    let h = image.as_ref().map_or(std::ptr::null_mut(), |v| v.0);
    let desc = wide(&match n {
        0 => String::new(),
        -1 => "Новые сообщения".into(),
        _ => format!("Непрочитанные · {n}"),
    });
    // The UI thread normally already owns an STA via OLE. Balance even S_FALSE.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if init.is_err() {
            return false;
        }
        let result = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
            .and_then(|task| {
                task.HrInit()?;
                task.SetOverlayIcon(Handle(hwnd), Icon(h), PCWSTR(desc.as_ptr()))
            });
        CoUninitialize();
        result.is_ok()
    }
}
impl Badges {
    pub(super) fn invalidate(&mut self) {
        self.overlay = None;
        self.applied = None;
        self.retry = None;
    }
    pub(super) fn update(
        &mut self,
        ctx: &Context,
        notify: &mut NOTIFYICONDATAW,
        tray: i64,
        task: i64,
    ) {
        if notify.hWnd.is_null() {
            return;
        }
        if self.original.is_null() {
            self.original = notify.hIcon;
        }
        if self.retry.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let mut failed = false;
        if self.applied != Some(tray) {
            let next = if tray == 0 { None } else { icon(tray, true) };
            let mut change = *notify;
            change.uFlags = NIF_ICON;
            change.hIcon = next.as_ref().map_or(self.original, |v| v.0);
            if unsafe { Shell_NotifyIconW(NIM_MODIFY, &change) } != 0 {
                notify.hIcon = change.hIcon;
                self.tray = next;
                self.applied = Some(tray);
            } else {
                failed = true;
            }
        }
        if self.overlay != Some(task) {
            if overlay(notify.hWnd, task) {
                self.overlay = Some(task)
            } else {
                failed = true;
            }
        }
        let delay = Duration::from_secs(8);
        if failed && self.retry.is_none() {
            ctx.request_repaint_after(delay);
        }
        self.retry = failed.then(|| Instant::now() + delay);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell23_icons() {
        for n in [-1, 1, 9, 10, 99, 100, 99999] {
            for tray in [true, false] {
                let rgba = picture(n, tray);
                assert!(icon(n, tray).is_some());
                if n > 0 {
                    assert!(
                        rgba.chunks_exact(4)
                            .any(|p| p[0] > 230 && p[1] > 230 && p[2] > 230)
                    );
                }
            }
        }
        assert_eq!(badge_text(100), "99+");
        assert_eq!(picture(500, false), picture(100, false));
        assert_ne!(picture(1, true), picture(2, true));
    }
}
