//! Edits use normalized image coordinates. Replay the same operations on the
//! small canvas and on the source pixels. Only a flattened PNG leaves this module.
use super::*;
#[cfg(target_os="macos")] use super::playback::poster;
use image::{Rgba, RgbaImage, imageops};
use matterflow::api::Result;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Pen,
    Arrow,
    Box,
    Oval,
    Text,
    Mask,
    Crop,
    Hand,
}
#[derive(Clone)]
struct StrokeOp {
    tool: Tool,
    points: Vec<Pos2>,
    ink: Color32,
    size: f32,
    text: String,
}
#[derive(Clone)]
enum Op {
    Draw(StrokeOp),
    Turn,
    Mirror(bool),
}
fn stroke(im: &mut RgbaImage, a: Pos2, b: Pos2, r: f32, ink: Rgba<u8>) {
    let delta = b - a;
    let steps = delta.length().ceil().max(1.) as usize;
    for i in 0..=steps {
        let at = a + delta * (i as f32 / steps as f32);
        for y in ((at.y - r).max(0.) as u32)..=((at.y + r) as u32).min(im.height() - 1) {
            let half = (r * r - (y as f32 - at.y).powi(2)).max(0.).sqrt();
            for x in ((at.x - half).max(0.) as u32)..=((at.x + half) as u32).min(im.width() - 1) {
                im.put_pixel(x, y, ink);
            }
        }
    }
}
fn caption(im: &mut RgbaImage, s: &str, at: Pos2, size: f32, ink: Rgba<u8>) -> Result<()> {
    use ab_glyph::{Font, FontArc, ScaleFont, point};
    use image::Pixel;
    #[cfg(target_os="macos")]
    let path=std::path::PathBuf::from("/System/Library/Fonts/Supplemental/Arial Bold.ttf");
    #[cfg(windows)]
    let path = std::path::PathBuf::from(std::env::var_os("WINDIR").ok_or(Error::LocalFile)?)
        .join("Fonts/seguisb.ttf");
    let font = FontArc::try_from_vec(std::fs::read(path).map_err(|_| Error::LocalFile)?)
        .map_err(|_| Error::LocalFile)?;
    let scaled = font.as_scaled(size);
    let mut x = at.x;
    for ch in s.chars() {
        let id = font.glyph_id(ch);
        let glyph = id.with_scale_and_position(size, point(x, at.y + scaled.ascent()));
        x += scaled.h_advance(id);
        if let Some(outline) = font.outline_glyph(glyph) {
            let start = outline.px_bounds().min;
            outline.draw(|x, y, a| {
                let x = start.x as i32 + x as i32;
                let y = start.y as i32 + y as i32;
                if x >= 0 && x < im.width() as i32 && y >= 0 && y < im.height() as i32 {
                    let mut pixel = ink;
                    pixel[3] = (a * 255.) as u8;
                    im.get_pixel_mut(x as u32, y as u32).blend(&pixel);
                }
            });
        }
        if x >= im.width() as f32 {
            break;
        }
    }
    Ok(())
}
fn render(mut im: RgbaImage, ops: &[Op]) -> Result<RgbaImage> {
    for op in ops {
        let draw = match op {
            Op::Turn => {
                im = imageops::rotate90(&im);
                continue;
            }
            Op::Mirror(horizontal) => {
                if *horizontal {
                    imageops::flip_horizontal_in_place(&mut im)
                } else {
                    imageops::flip_vertical_in_place(&mut im)
                }
                continue;
            }
            Op::Draw(draw) => draw,
        };
        let dims = vec2(im.width() as f32, im.height() as f32);
        let point = |p: Pos2| (p.to_vec2() * dims).to_pos2();
        let a = point(draw.points[0]);
        let b = point(*draw.points.last().unwrap());
        let rect = Rect::from_two_pos(a, b);
        let ink = Rgba(draw.ink.to_srgba_unmultiplied());
        let size = (draw.size * dims.min_elem()).clamp(1., 180.);
        let r = (size / 2.).max(0.65);
        match draw.tool {
            Tool::Crop | Tool::Mask => {
                let x = (rect.min.x.floor() as u32).min(im.width() - 1);
                let y = (rect.min.y.floor() as u32).min(im.height() - 1);
                let w = (rect.max.x.ceil() as u32).min(im.width()).saturating_sub(x);
                let h = (rect.max.y.ceil() as u32)
                    .min(im.height())
                    .saturating_sub(y);
                if w == 0 || h == 0 {
                    continue;
                }
                if draw.tool == Tool::Crop {
                    im = imageops::crop_imm(&im, x, y, w, h).to_image();
                } else {
                    let cell = ((dims.min_elem() / 55.) as u32).clamp(9, 128);
                    for top in (y..y + h).step_by(cell as usize) {
                        for left in (x..x + w).step_by(cell as usize) {
                            let bottom = (top + cell).min(y + h);
                            let right = (left + cell).min(x + w);
                            let mut sums = [0u32; 3];
                            let area = (bottom - top) * (right - left);
                            for j in top..bottom {
                                for i in left..right {
                                    let pixel = im.get_pixel(i, j);
                                    for k in 0..3 {
                                        sums[k] += pixel[k] as u32
                                    }
                                }
                            }
                            let avg = Rgba([
                                (sums[0] / area) as u8,
                                (sums[1] / area) as u8,
                                (sums[2] / area) as u8,
                                255,
                            ]);
                            for j in top..bottom {
                                for i in left..right {
                                    im.put_pixel(i, j, avg)
                                }
                            }
                        }
                    }
                }
            }
            Tool::Text => caption(&mut im, &draw.text, a, (size * 5.).clamp(9., 650.), ink)?,
            Tool::Pen => {
                let mut last = a;
                for p in &draw.points {
                    let p = point(*p);
                    stroke(&mut im, last, p, r, ink);
                    last = p
                }
            }
            Tool::Box => {
                let mut prev = a;
                for v in [pos2(b.x, a.y), b, pos2(a.x, b.y), a] {
                    stroke(&mut im, prev, v, r, ink);
                    prev = v;
                }
            }
            Tool::Arrow => {
                stroke(&mut im, a, b, r, ink);
                let d = (b - a).normalized() * ((size * 4.).max(7.).min(a.distance(b) * 0.45));
                for end in [b - d + d.rot90() * 0.55, b - d - d.rot90() * 0.55] {
                    stroke(&mut im, b, end, r, ink);
                }
            }
            Tool::Oval => {
                let mut prev = rect.right_center();
                for i in 1..=144 {
                    let t = std::f32::consts::TAU * (i as f32 / 144.);
                    let p = rect.center() + vec2(t.cos(), t.sin()) * rect.size() / 2.;
                    stroke(&mut im, prev, p, r, ink);
                    prev = p;
                }
            }
            Tool::Hand => {}
        }
    }
    Ok(im)
}
fn preview(im: &RgbaImage) -> RgbaImage {
    let ratio = (1600. / im.width().max(im.height()) as f32).min(1.);
    if ratio >= 1. {
        im.clone()
    } else {
        imageops::thumbnail(
            im,
            ((im.width() as f32 * ratio) as u32).max(1),
            ((im.height() as f32 * ratio) as u32).max(1),
        )
    }
}
fn rgba(im: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], im.as_raw())
}
fn encode(im: RgbaImage) -> Result<Vec<u8>> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            im.as_raw(),
            im.width(),
            im.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| Error::LocalFile)?;
    Ok(out)
}

type Job<T> = std::sync::mpsc::Receiver<Result<T>>;
fn background<T: Send + 'static>(
    ctx: &Context,
    s: &Controller,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Job<T> {
    let ctx = ctx.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    s.rt.spawn_blocking(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
            .unwrap_or(Err(Error::LocalFile));
        if tx.send(r).is_ok() {
            ctx.request_repaint();
        }
    });
    rx
}
fn load(f: &crate::controller::Attachment) -> Result<RgbaImage> {
    let bytes = if let Some(b) = &f.image {
        b.clone()
    } else {
        matterflow::files::local(&f.path)?;
        let meta = f.path.symlink_metadata().map_err(|_| Error::LocalFile)?;
        if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
            return Err(Error::TooLarge);
        }
        use std::io::Read;
        let mut data = Vec::new();
        std::fs::File::open(&f.path)
            .and_then(|v| v.take(64 * 1024 * 1024 + 1).read_to_end(&mut data))
            .map_err(|_| Error::LocalFile)?;
        Arc::new(data)
    };
    let reader = || {
        image::ImageReader::new(std::io::Cursor::new(bytes.as_slice()))
            .with_guessed_format()
            .map_err(|_| Error::LocalFile)
    };
    let (w, h) = reader()?.into_dimensions().map_err(|_| Error::LocalFile)?;
    if w == 0 || h == 0 || w.saturating_mul(h) > 36_000_000 {
        return Err(Error::TooLarge);
    }
    let mut reader = reader()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode().map_err(|_| Error::LocalFile)?.into_rgba8())
}
#[cfg(windows)]
fn poster(path: &std::path::Path) -> Option<ColorImage> {
    use windows::{
        Storage::{
            FileProperties::{ThumbnailMode, ThumbnailType},
            StorageFile,
            Streams::DataReader,
        },
        Win32::System::WinRT::*,
        core::HSTRING,
    };
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok()? }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    let _guard = Guard;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))
        .ok()?
        .join()
        .ok()?;
    let thumb = file
        .GetThumbnailAsyncOverloadDefaultOptions(ThumbnailMode::VideosView, 144)
        .ok()?
        .join()
        .ok()?;
    if thumb.Type().ok()? != ThumbnailType::Image {
        return None;
    }
    let n = thumb.Size().ok()?;
    if n == 0 || n > 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&thumb.GetInputStreamAt(0).ok()?).ok()?;
    reader.LoadAsync(n as u32).ok()?.join().ok()?;
    let mut data = vec![0; n as usize];
    reader.ReadBytes(&mut data).ok()?;
    Some(rgba(
        &image::load_from_memory(&data)
            .ok()?
            .thumbnail(140, 106)
            .into_rgba8(),
    ))
}
struct Tile {
    size: u64,
    picture: Option<TextureHandle>,
    video: bool,
    failed: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum FileIssue {
    Checking,
    Unavailable,
    Oversize,
    Disabled,
}

impl FileIssue {
    fn check(tile: Option<&Tile>, uploaded: bool, max: u64, disabled: bool) -> Option<Self> {
        match tile {
            _ if disabled => Some(Self::Disabled),
            Some(t) if t.failed => Some(Self::Unavailable),
            Some(t) if t.size > max => Some(Self::Oversize),
            None if !uploaded => Some(Self::Checking),
            _ => None,
        }
    }

    fn label(self, l: Lang) -> &'static str {
        match self {
            Self::Checking => l.t("Проверка…", "Checking…"),
            Self::Unavailable => l.t("Недоступен", "Unavailable"),
            Self::Oversize => l.t("Превышен размер", "Too large"),
            Self::Disabled => l.t("Вложения запрещены", "Files disabled"),
        }
    }

    pub(super) fn hint(self, l: Lang) -> &'static str {
        match self {
            Self::Checking => l.t("Проверяем вложения…", "Checking attachments…"),
            Self::Unavailable => l.t(
                "Файл недоступен. Уберите его и добавьте заново.",
                "File unavailable. Remove it and attach it again.",
            ),
            Self::Oversize => l.t(
                "Размер файла превышает ограничение сервера.",
                "File exceeds the server size limit.",
            ),
            Self::Disabled => l.t(
                "На этом сервере вложения отключены.",
                "Attachments are disabled on this server.",
            ),
        }
    }
}

type PendingPreview = (u64, Job<(u64, Option<ColorImage>, bool)>);
#[derive(Default)]
pub(super) struct Uploads {
    tiles: std::collections::HashMap<u64, Tile>,
    reading: Option<PendingPreview>,
    editor: Option<Editor>,
}
struct Editor {
    id: u64,
    chat: String,
    window: ViewportId,
    source: Option<Arc<RgbaImage>>,
    small: Option<Arc<RgbaImage>>,
    opening: Option<Job<(RgbaImage, RgbaImage)>>,
    redraw: Option<Job<ColorImage>>,
    save: Option<Job<Vec<u8>>>,
    texture: Option<TextureHandle>,
    ops: Vec<Op>,
    undo: Vec<Op>,
    pen: Option<StrokeOp>,
    mode: Tool,
    ink: Color32,
    size: f32,
    caption: String,
    zoom: f32,
    pan: Vec2,
    dirty: bool,
    error: Option<Error>,
}
fn texture(ctx: &Context, img: ColorImage) -> TextureHandle {
    ctx.load_texture("local-preview", img, TextureOptions::LINEAR)
}
fn style(f: &crate::controller::Attachment) -> (bool, bool) {
    let ext = f
        .path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    (
        f.image.is_some() || matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"),
        matches!(ext.as_str(), "mp4" | "avi" | "m4v" | "mkv" | "mov" | "webm"),
    )
}
fn limit(cfg: &serde_json::Value) -> u64 {
    let n = &cfg["MaxFileSize"];
    n.as_u64()
        .or_else(|| n.as_str()?.parse().ok())
        .unwrap_or(u64::MAX)
}
impl Uploads {
    pub fn editing(&self) -> bool {
        self.editor.is_some()
    }
    pub fn cleanup(&mut self, s: &Controller) {
        let exists = |id: u64| {
            s.chat
                .attached
                .values()
                .any(|files| files.iter().any(|v| v.id == id))
        };
        self.tiles.retain(|id, _| exists(*id));
        if self.editor.as_ref().is_some_and(|e| {
            !exists(e.id)
                || !s.chat.valid_slot(&e.chat)
                || e.chat
                    .split_once(':')
                    .is_some_and(|(_, root)| !matches!(&s.chat.panel,Panel::Thread(id) if id==root))
        }) {
            self.editor = None;
        }
    }
    pub fn strip(
        &mut self,
        ui: &mut Ui,
        s: &mut Controller,
        ch: &str,
        l: Lang,
        compact: bool,
    ) -> Option<FileIssue> {
        let ctx = ui.ctx().clone();
        let t = |a, b| l.t(a, b);
        if let Some((id, job)) = &self.reading
            && let Ok(result) = job.try_recv()
        {
            let tile = match result {
                Ok((size, thumb, video)) => Tile {
                    size,
                    picture: thumb.map(|v| texture(&ctx, v)),
                    video,
                    failed: false,
                },
                Err(_) => Tile {
                    size: 0,
                    picture: None,
                    video: false,
                    failed: true,
                },
            };
            self.tiles.insert(*id, tile);
            self.reading = None;
        }
        let files = s.chat.attached.get(ch)?;
        if self.reading.is_none()
            && let Some(file) = files
                .iter()
                .find(|f| !self.tiles.contains_key(&f.id) && f.uploaded.is_none())
        {
            let file = file.clone();
            let id = file.id;
            let job = background(&ctx, s, move || {
                let (picture, video) = style(&file);
                let size = if let Some(b) = &file.image {
                    b.len() as u64
                } else {
                    matterflow::files::local(&file.path)?;
                    let meta = file.path.symlink_metadata().map_err(|_| Error::LocalFile)?;
                    if !meta.is_file() || meta.len() == 0 {
                        return Err(Error::LocalFile);
                    }
                    meta.len()
                };
                let thumb = if picture {
                    load(&file).ok().map(|img| {
                        let scale = (140. / img.width() as f32)
                            .min(106. / img.height() as f32)
                            .min(1.);
                        rgba(&imageops::thumbnail(
                            &img,
                            (img.width() as f32 * scale).max(1.) as u32,
                            (img.height() as f32 * scale).max(1.) as u32,
                        ))
                    })
                } else if video {
                    poster(&file.path)
                } else {
                    None
                };
                Ok((size, thumb, video))
            });
            self.reading = Some((id, job));
        }
        let mut open = None;
        let mut remove = None;
        let mut reorder = None;
        let mut invalid = None;
        let max = limit(&s.chat.extra.cfg);
        let disabled = s.chat.extra.cfg["EnableFileAttachments"] == false
            || s.chat.extra.cfg["EnableFileAttachments"] == "false";
        let tile_width = ui.available_width().clamp(96., 190.);
        // A wheel over attachments should move the strip, not hide it in
        // the parent scroller. Leave the direction unchanged elsewhere.
        let previous_direction = ui.style().always_scroll_the_only_direction;
        ui.style_mut().always_scroll_the_only_direction = true;
        ScrollArea::horizontal()
            .id_salt(("attachments", s.slot, ch))
            .max_height(if compact { 30. } else { 70. })
            .auto_shrink([false, true])
            .scroll_source(
                egui::scroll_area::ScrollSource::SCROLL_BAR
                    | egui::scroll_area::ScrollSource::MOUSE_WHEEL,
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut from = None;
                    let mut to = None;
                    for (i, file) in files.iter().enumerate() {
                        let tile = self.tiles.get(&file.id);
                        let issue = FileIssue::check(tile, file.uploaded.is_some(), max, disabled);
                        let pending = issue == Some(FileIssue::Checking);
                        let failed = issue.filter(|_| !pending);
                        if invalid.is_none()
                            || invalid == Some(FileIssue::Checking) && failed.is_some()
                        {
                            invalid = issue;
                        }
                        let image = style(file).0 && file.uploaded.is_none();
                        let (r, row) = ui.allocate_exact_size(
                            if compact { vec2(tile_width, 30.) } else { vec2(if image { 105. } else { 190. }, 62.) },
                            Sense::click_and_drag(),
                        );
                        if row.drag_stopped_by(PointerButton::Primary) {
                            from = Some(i)
                        }
                        if row.contains_pointer() {
                            to = Some(i)
                        }
                        let name = if file.image.is_some()
                            && file.path.to_str() != Some("Clipboard.png")
                        {
                            "Edited.png".to_owned()
                        } else {
                            file.path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        };
                        let frame = if row.hovered() || row.dragged() {
                            selected_color()
                        } else {
                            field_color()
                        };
                        ui.painter().rect_filled(r, 10, frame);
                        let left = if compact {
                            place(r.left() + 4., r.top() + 3., 24., 24.)
                        } else if image {
                            r.shrink(3.)
                        } else {
                            let side = if compact { 24. } else { 48. };
                            place(r.left() + 4., r.center().y - side * 0.5, side, side)
                        };
                        if let Some(issue) = failed {
                            // Reserve the icon slot. Stacking a warning over a thumbnail
                            // or placing it below the scroll viewport makes it unreadable.
                            let icon = if image {
                                r.left_center() + vec2(15., 0.)
                            } else {
                                left.center()
                            };
                            mark(ui, icon, "circle-alert", 19., bad_color());
                            let (x, y, width, size) = if image {
                                (29., r.height() * 0.5, 50., 12.)
                            } else if compact {
                                (32., 21., 129., 11.)
                            } else {
                                (57., 41., 128., 12.)
                            };
                            truncated(
                                ui,
                                r.left_top() + vec2(x, y),
                                if image {
                                    t("Ошибка", "Error")
                                } else {
                                    issue.label(l)
                                },
                                font(size),
                                bad_color(),
                                width,
                            );
                        } else if let Some(pic) = tile.and_then(|a| a.picture.as_ref()) {
                            let size = pic.size_vec2();
                            let sz = size * (left.width() / size.x).min(left.height() / size.y);
                            ui.painter().image(
                                pic.id(),
                                Rect::from_center_size(left.center(), sz),
                                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                Color32::WHITE,
                            );
                        } else if pending {
                            ui.place(
                                Rect::from_center_size(left.center(), Vec2::splat(18.)),
                                Spinner::new(),
                            );
                        } else {
                            mark(
                                ui,
                                left.center(),
                                if tile.is_some_and(|a| a.video) {
                                    "video"
                                } else if image {
                                    "image"
                                } else {
                                    "file-text"
                                },
                                23.,
                                acc_color(),
                            );
                        }
                        let details = tile.map_or_else(
                            || {
                                if file.uploaded.is_some() {
                                    t("На сервере", "Uploaded").into()
                                } else {
                                    "…".into()
                                }
                            },
                            |a| {
                                let suffix = file
                                    .path
                                    .extension()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .to_uppercase();
                                let size = if a.size >= 1048576 {
                                    format!("{:.1} MB", a.size as f64 / 1048576.)
                                } else {
                                    format!("{} KB", a.size.div_ceil(1024))
                                };
                                format!("{suffix} · {size}")
                            },
                        );
                        if !image && compact {
                            if failed.is_some() {
                                truncated(
                                    ui,
                                    r.left_top() + vec2(32., 8.),
                                    &name,
                                    semibold(12.),
                                    txt_color(),
                                    129.,
                                );
                            } else {
                                truncated(
                                    ui,
                                    r.left_center() + vec2(34., 0.),
                                    &name,
                                    semibold(13.),
                                    txt_color(),
                                    125.,
                                );
                            }
                        } else if !image {
                            truncated(
                                ui,
                                r.left_top() + vec2(57., 21.),
                                &name,
                                semibold(13.),
                                txt_color(),
                                102.,
                            );
                            if failed.is_none() {
                                truncated(
                                    ui,
                                    r.left_top() + vec2(57., 41.),
                                    &details,
                                    font(12.),
                                    dim_color(),
                                    128.,
                                );
                            }
                        }
                        if failed.is_some() {
                            ui.painter().rect_stroke(
                                r,
                                10,
                                Stroke::new(1.5_f32, bad_color()),
                                StrokeKind::Inside,
                            );
                        }
                        let end = r.right_top() + vec2(-13., if compact { 15. } else { 13. });
                        let del = ui.interact(
                            Rect::from_center_size(end, Vec2::splat(23.)),
                            row.id.with("remove"),
                            Sense::click(),
                        );
                        ui.painter().circle_filled(
                            end,
                            10.,
                            if del.hovered() {
                                bad_color()
                            } else {
                                Color32::from_black_alpha(172)
                            },
                        );
                        mark(ui, end, "x", 14., Color32::WHITE);
                        if del.on_hover_text(t("Убрать", "Remove")).clicked() {
                            remove = Some(i)
                        } else if row.clicked() && image {
                            open = Some(file.clone());
                        }
                        if row.dragged()
                            && let Some(mouse) = ctx.pointer_interact_pos()
                        {
                            let p = ctx.layer_painter(LayerId::new(Order::Tooltip, row.id));
                            let r = Rect::from_center_size(mouse, vec2(86., 46.));
                            p.rect_filled(r, 8, selected_color());
                            if let Some(pic) = tile.and_then(|a| a.picture.as_ref()) {
                                let sz = pic.size_vec2();
                                p.image(
                                    pic.id(),
                                    Rect::from_center_size(
                                        mouse,
                                        sz * (84. / sz.x).min(44. / sz.y),
                                    ),
                                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                    Color32::WHITE,
                                );
                            } else {
                                p.text(
                                    mouse,
                                    Align2::CENTER_CENTER,
                                    name.chars().take(10).collect::<String>(),
                                    font(12.),
                                    txt_color(),
                                );
                            }
                        }
                        if i == 0 {
                            qa_rect(ui, s, "qa_attachment", r);
                        }
                        row.on_hover_cursor(if image {
                            CursorIcon::PointingHand
                        } else {
                            CursorIcon::Grab
                        })
                        .on_hover_text(format!(
                            "{name}\n{}",
                            issue.map_or(details.as_str(), |v| v.hint(l))
                        ));
                    }
                    reorder = from.zip(to);
                });
            });
        ui.style_mut().always_scroll_the_only_direction = previous_direction;
        if let Some(file) = open {
            let id = file.id;
            let opening = background(&ctx, s, move || {
                let full = load(&file)?;
                let small = preview(&full);
                Ok((full, small))
            });
            self.editor = Some(Editor {
                id,
                chat: ch.into(),
                window: ctx.viewport_id(),
                source: None,
                small: None,
                opening: Some(opening),
                redraw: None,
                save: None,
                texture: None,
                ops: vec![],
                undo: vec![],
                pen: None,
                mode: Tool::Pen,
                ink: Color32::from_rgb(240, 75, 77),
                size: 5.,
                caption: String::new(),
                zoom: 1.,
                pan: Vec2::ZERO,
                dirty: false,
                error: None,
            });
        }
        let files = s.chat.attached.get_mut(ch).unwrap();
        if let Some(i) = remove {
            self.tiles.remove(&files.remove(i).id);
        } else if let Some((a, b)) = reorder
            && a != b
        {
            let f = files.remove(a);
            files.insert(b, f);
        }
        if files.is_empty() {
            s.chat.attached.remove(ch);
        }
        invalid
    }
    pub fn dialog(&mut self, ctx: &Context, s: &mut Controller, l: Lang) {
        let Some(e) = &mut self.editor else { return };
        if ctx.viewport_id() != e.window {
            return;
        }
        if !s.chat.valid_slot(&e.chat) {
            self.editor = None;
            return;
        }
        if let Some(job) = &e.save
            && let Ok(result) = job.try_recv()
        {
            e.save = None;
            match result {
                Ok(data) if (data.len() as u64) <= limit(&s.chat.extra.cfg) => {
                    if let Some(f) = s
                        .chat
                        .attached
                        .get_mut(&e.chat)
                        .and_then(|v| v.iter_mut().find(|v| v.id == e.id))
                    {
                        self.tiles.remove(&f.id);
                        f.id = rand::random();
                        f.image = Some(Arc::new(data));
                        f.uploaded = None;
                    }
                    self.editor = None;
                    ctx.request_repaint();
                    return;
                }
                Ok(_) => e.error = Some(Error::TooLarge),
                Err(err) => e.error = Some(err),
            }
        }
        if e.show(ctx, s, l) {
            self.editor = None;
            ctx.request_repaint();
        }
    }
}
impl Editor {
    fn push(&mut self, op: Op) {
        if self.ops.len() >= 100 {
            self.error = Some(Error::TooLarge);
            return;
        }
        self.ops.push(op);
        self.undo.clear();
        self.dirty = true;
        self.error = None;
    }
    fn show(&mut self, ctx: &Context, s: &Controller, l: Lang) -> bool {
        if let Some(job) = &self.opening
            && let Ok(result) = job.try_recv()
        {
            self.opening = None;
            match result {
                Ok((full, small)) => {
                    self.source = Some(Arc::new(full));
                    self.texture = Some(texture(ctx, rgba(&small)));
                    self.small = Some(Arc::new(small));
                }
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(job) = &self.redraw
            && let Ok(result) = job.try_recv()
        {
            self.redraw = None;
            match result {
                Ok(img) => self.texture = Some(texture(ctx, img)),
                Err(e) => self.error = Some(e),
            }
        }
        if self.dirty
            && self.redraw.is_none()
            && let Some(base) = self.small.clone()
        {
            let ops = self.ops.clone();
            self.dirty = false;
            self.redraw = Some(background(ctx, s, move || {
                render((*base).clone(), &ops).map(|v| rgba(&v))
            }));
        }
        let busy = self.save.is_some() || self.redraw.is_some() || self.opening.is_some();
        let t = |a, b| l.t(a, b);
        let mut close = false;
        let modal = kit::modal("image-editor").show(ctx, |ui| {
            let bounds = ctx.content_rect().size() - vec2(66., 76.);
            ui.set_width(bounds.x.clamp(250., 1150.));
            ui.horizontal_wrapped(|ui| {
                ui.label(title(t("Изображение", "Image"), 18.));
                if let Some(im) = &self.source {
                    ui.label(small(format!("{} × {}", im.width(), im.height())));
                }
                if busy {
                    ui.spinner();
                }
                if let Some(err) = self.error {
                    ui.colored_label(bad_color(), l.error(err));
                }
            });
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (tool, name) in [
                        (Tool::Pen, t("Кисть", "Brush")),
                        (Tool::Arrow, t("Стрелка", "Arrow")),
                        (Tool::Box, t("Рамка", "Box")),
                        (Tool::Oval, t("Эллипс", "Ellipse")),
                        (Tool::Text, t("Текст", "Text")),
                        (Tool::Mask, t("Мозаика", "Pixelate")),
                        (Tool::Crop, t("Обрезка", "Crop")),
                        (Tool::Hand, t("Рука", "Pan")),
                    ] {
                        ui.selectable_value(&mut self.mode, tool, name);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let mut rgb = [self.ink.r(), self.ink.g(), self.ink.b()];
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        self.ink = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                    }
                    ui.spacing_mut().slider_width = 76.;
                    ui.add(
                        Slider::new(&mut self.size, 1.0..=25.)
                            .integer()
                            .suffix(" px"),
                    );
                    if self.mode == Tool::Text {
                        ui.add(
                            TextEdit::singleline(&mut self.caption)
                                .char_limit(180)
                                .desired_width(165.)
                                .hint_text(t("Текст, затем клик", "Type, then click")),
                        );
                    }
                    if ui
                        .button("↻ 90°")
                        .on_hover_text(t("Повернуть", "Rotate"))
                        .clicked()
                    {
                        self.push(Op::Turn);
                        self.pan = Vec2::ZERO;
                    }
                    if ui
                        .button("↔")
                        .on_hover_text(t("Отразить по горизонтали", "Flip horizontally"))
                        .clicked()
                    {
                        self.push(Op::Mirror(true))
                    }
                    if ui
                        .button("↕")
                        .on_hover_text(t("Отразить по вертикали", "Flip vertically"))
                        .clicked()
                    {
                        self.push(Op::Mirror(false))
                    }
                    // egui's COMMAND match accepts Shift too. Consume redo first.
                    let redo_key = !busy && ui.input_mut(|i| {
                        (cfg!(target_os = "macos")
                            && i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z))
                            || i.consume_key(Modifiers::COMMAND, Key::Y)
                    });
                    if (ui
                        .add_enabled(!self.ops.is_empty(), button("↶"))
                        .on_hover_text(desktop_text!("Ctrl+Z","⌘Z"))
                        .clicked()
                        || (!busy && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z))))
                        && let Some(op) = self.ops.pop()
                    {
                        self.undo.push(op);
                        self.dirty = true;
                    }
                    if (ui
                        .add_enabled(!self.undo.is_empty(), button("↷"))
                        .on_hover_text(desktop_text!("Ctrl+Y","⇧⌘Z"))
                        .clicked()
                        || redo_key)
                        && let Some(op) = self.undo.pop()
                    {
                        self.ops.push(op);
                        self.dirty = true;
                    }
                    if ui.add(button(t("Сброс", "Reset"))).clicked() {
                        self.ops.clear();
                        self.undo.clear();
                        self.dirty = true;
                        self.pan = Vec2::ZERO;
                        self.zoom = 1.;
                        self.error = None;
                    }
                });
            });
            let height =
                (bounds.y - 155. - if self.error.is_some() { 22. } else { 0. }).clamp(90., 810.);
            let (r, b) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
            qa_rect(ui, s, "qa_edit_canvas", r);
            ui.painter().rect_filled(r, 10, rail_color());
            if let Some(tex) = &self.texture {
                let base = tex.size_vec2();
                let fit = (r.width() / base.x).min(r.height() / base.y);
                if b.hovered()
                    && let Some(at) = b.hover_pos()
                {
                    let dy = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
                    let next = (self.zoom * (dy * 0.003).exp()).clamp(0.25, 12.);
                    let pivot = at - r.center();
                    self.pan = pivot + (self.pan - pivot) * (next / self.zoom);
                    self.zoom = next;
                }
                let size = base * fit * self.zoom;
                let move_mode = self.mode == Tool::Hand
                    || b.dragged_by(PointerButton::Middle)
                    || ui.input(|i| i.key_down(Key::Space));
                if move_mode && b.dragged() {
                    self.pan += b.drag_delta();
                }
                let limit = (size + r.size()) * 0.5 - vec2(22., 22.);
                self.pan = self.pan.clamp(-limit, limit);
                let image = Rect::from_center_size(r.center() + self.pan, size);
                let painter = ui.painter().with_clip_rect(r);
                painter.image(
                    tex.id(),
                    image,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
                if b.hovered() {
                    ctx.set_cursor_icon(if move_mode {
                        CursorIcon::Grab
                    } else {
                        CursorIcon::Crosshair
                    });
                }
                let point = |at: Pos2| {
                    ((at - image.min) / size)
                        .clamp(Vec2::ZERO, Vec2::splat(1.))
                        .to_pos2()
                };
                if !busy
                    && !move_mode
                    && !self.dirty
                    && let Some(at) = b.interact_pointer_pos()
                {
                    let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
                    if (b.drag_started_by(PointerButton::Primary) || b.clicked())
                        && image.contains(start)
                    {
                        self.pen = Some(StrokeOp {
                            tool: self.mode,
                            points: vec![point(start)],
                            ink: self.ink,
                            size: self.size / size.min_elem(),
                            text: self.caption.clone(),
                        });
                    }
                    if let Some(op) = &mut self.pen {
                        if op.tool != Tool::Pen {
                            op.points.truncate(1);
                        }
                        if op.points.len() < 5000 {
                            op.points.push(point(at));
                        }
                        let pos = |n: Pos2| image.min + n.to_vec2() * size;
                        let a = pos(op.points[0]);
                        let b = pos(*op.points.last().unwrap());
                        let box_r = Rect::from_two_pos(a, b);
                        let ink = Stroke::new(self.size, self.ink);
                        match op.tool {
                            Tool::Pen => {
                                painter.add(Shape::line(
                                    op.points.iter().map(|p| pos(*p)).collect(),
                                    ink,
                                ));
                            }
                            Tool::Arrow => painter.arrow(a, b - a, ink),
                            Tool::Oval => {
                                painter.add(Shape::ellipse_stroke(
                                    box_r.center(),
                                    box_r.size() / 2.,
                                    ink,
                                ));
                            }
                            Tool::Box => {
                                painter.rect_stroke(box_r, 0, ink, StrokeKind::Middle);
                            }
                            Tool::Crop | Tool::Mask => {
                                painter.rect_filled(box_r, 0, Color32::from_black_alpha(85));
                                painter.rect_stroke(
                                    box_r,
                                    0,
                                    Stroke::new(1.5_f32, Color32::WHITE),
                                    StrokeKind::Inside,
                                );
                            }
                            _ => {}
                        }
                    }
                }
                if (b.drag_stopped_by(PointerButton::Primary) || b.clicked())
                    && let Some(op) = self.pen.take()
                    && match op.tool {
                        Tool::Text => !op.text.trim().is_empty(),
                        Tool::Pen => true,
                        _ => op.points[0].distance(*op.points.last().unwrap()) > 0.001,
                    }
                {
                    if op.tool == Tool::Crop {
                        self.pan = Vec2::ZERO;
                        self.zoom = 1.;
                    }
                    self.push(Op::Draw(op));
                    ctx.request_repaint();
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add(button(t("Отмена", "Cancel"))).clicked() {
                    close = true
                }
                if ui.button(format!("{:.0}%", self.zoom * 100.)).clicked() {
                    self.zoom = 1.;
                    self.pan = Vec2::ZERO;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let apply = ui.add_enabled(
                        !busy && !self.dirty && self.error.is_none() && self.source.is_some(),
                        primary(t("Применить", "Apply")),
                    );
                    qa_rect(ui, s, "qa_edit_apply", apply.rect);
                    if apply.clicked() {
                        if self.ops.is_empty() {
                            close = true;
                        } else if let Some(original) = self.source.clone() {
                            let ops = self.ops.clone();
                            self.save = Some(background(ctx, s, move || {
                                encode(render((*original).clone(), &ops)?)
                            }));
                        }
                    }
                });
            });
        });
        if self.dirty {
            ctx.request_repaint()
        }
        close || modal.should_close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_warnings_distinguish_validation_from_file_and_server_errors() {
        let mut tile = Tile {
            size: 12,
            picture: None,
            video: false,
            failed: false,
        };
        assert_eq!(
            FileIssue::check(None, false, 12, false),
            Some(FileIssue::Checking)
        );
        assert_eq!(FileIssue::check(None, true, 12, false), None);
        assert_eq!(FileIssue::check(Some(&tile), false, 12, false), None);
        assert_eq!(
            FileIssue::check(Some(&tile), false, 11, false),
            Some(FileIssue::Oversize)
        );
        tile.failed = true;
        assert_eq!(
            FileIssue::check(Some(&tile), false, 12, false),
            Some(FileIssue::Unavailable)
        );
        assert_eq!(
            FileIssue::check(Some(&tile), false, 12, true),
            Some(FileIssue::Disabled)
        );
    }
    #[test]
    fn local_editor_flatten_crop_mirror_redaction() {
        let src = RgbaImage::from_fn(160, 100, |x, y| Rgba([x as u8, y as u8, 12, 255]));
        let op = |tool| {
            Op::Draw(StrokeOp {
                tool,
                points: vec![pos2(0.25, 0.2), pos2(0.75, 0.8)],
                ink: Color32::RED,
                size: 0.03,
                text: "Тест".to_string(),
            })
        };
        let out = render(src.clone(), &[op(Tool::Mask)]).unwrap();
        assert_ne!(src.get_pixel(43, 26), out.get_pixel(43, 26));
        for kind in [Tool::Pen, Tool::Box, Tool::Oval, Tool::Text, Tool::Arrow] {
            assert_ne!(render(src.clone(), &[op(kind)]).unwrap(), src)
        }
        let edited = render(
            src.clone(),
            &[
                op(Tool::Crop),
                Op::Turn,
                Op::Mirror(true),
                Op::Mirror(false),
            ],
        )
        .unwrap();
        assert_eq!(edited.dimensions(), (60, 80));
        assert_eq!(src.dimensions(), (160, 100));
        assert_eq!(
            image::load_from_memory(&encode(edited.clone()).unwrap())
                .unwrap()
                .into_rgba8(),
            edited
        );
    }
}
