//! Six SVGs and optional bundled artwork. One repeated textured quad,
//! independent of scroll position. User photographs never leave the device.
use super::*;
#[path = "appearance.rs"]
mod appearance;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum Fill {
    Solid,
    Gradient,
    Photo,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Style {
    #[serde(default)]
    package: Option<String>,
    fill: Fill,
    pattern: Option<u8>,
    start: [u8; 3],
    end: [u8; 3],
    #[serde(default)]
    manual: Option<bool>,
    opacity: u8,
    scale: u8,
    shade: u8,
    photo: Option<PathBuf>,
}
#[cfg(target_os = "macos")]
const YADRO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/yadro.png"));
#[cfg(not(target_os = "macos"))]
const YADRO: &[u8] = &[];
const YADRO_INDEX: u8 = 6;
fn palette(index: u8, light: bool) -> [u32; 3] {
    COLORS.get(index as usize).unwrap_or(&COLORS[0])[light as usize]
}
const COLORS: [[[u32; 3]; 2]; 6] = [
    [
        [0x121823, 0x142131, 0xa6cef2],
        [0xf6f8fc, 0xe9f2fe, 0x254e80],
    ],
    [
        [0x18182d, 0x101829, 0xc6b6ff],
        [0xf4f3fc, 0xeceffc, 0x614a93],
    ],
    [
        [0x0d2027, 0x12212c, 0x80d7c9],
        [0xedf7f6, 0xedf5fb, 0x106353],
    ],
    [
        [0x161d26, 0x141d31, 0xb8cedf],
        [0xf3f6fa, 0xe7eff6, 0x36516c],
    ],
    [
        [0x211a28, 0x1e1b30, 0xefbde4],
        [0xfcf5f8, 0xf5eff9, 0x884b76],
    ],
    [
        [0x112322, 0x162227, 0xa4dfbd],
        [0xf2f9f4, 0xe9f5ef, 0x307758],
    ],
];
fn rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}
fn color(v: [u8; 3]) -> Color32 {
    Color32::from_rgb(v[0], v[1], v[2])
}
impl Style {
    fn neutral(&self) -> bool {
        graphite::active()
            && self.package.is_none()
            && matches!(self.pattern, Some(0 | YADRO_INDEX))
            && self.manual != Some(true)
            && self.fill == Fill::Gradient
            && COLORS
                .iter()
                .any(|pair| self.start == rgb(pair[0][0]) && self.end == rgb(pair[0][1]))
    }
    fn colors(&self) -> ([u8; 3], [u8; 3]) {
        if self.neutral() {
            ([18; 3], [18; 3])
        } else {
            (self.start, self.end)
        }
    }

    // Switch only palette-derived colours. Keep the actual pattern, photo, custom
    // colours and manual opacity independent of the chrome.
    fn for_palette(&self, light: bool) -> Self {
        let mut next = self.clone();
        if self.fill == Fill::Gradient
            && let Some(pair) = COLORS.iter().find(|pair| {
                let [a, b, _] = pair[(!light) as usize];
                self.start == rgb(a) && self.end == rgb(b)
            })
        {
            next.start = rgb(pair[light as usize][0]);
            next.end = rgb(pair[light as usize][1]);
        }
        if self.manual == Some(false) && self.package.is_none() {
            next.opacity = if light { 5 } else { 7 };
        }
        next
    }
    pub(super) fn migrate(&mut self, light: bool) {
        if self.manual.is_some() {
            return;
        }
        let old = if self.package.is_some() {
            if light { 6 } else { 9 }
        } else if light {
            11
        } else {
            15
        };
        let auto = self.opacity == old;
        if auto {
            self.opacity = if light { 5 } else { 7 };
        }
        self.manual = Some(!auto);
    }
    fn preset(light: bool, index: u8) -> Self {
        let [a, b, _] = palette(index, light);
        Self {
            package: None,
            fill: Fill::Gradient,
            pattern: Some(index),
            start: rgb(a),
            end: rgb(b),
            manual: Some(false),
            opacity: if light { 5 } else { 7 },
            scale: 100,
            shade: 30,
            photo: None,
        }
    }
}
pub(super) fn scope(s: &Controller, light: bool) -> String {
    format!("{}-{}-{}", s.slot, s.chat.dm_scope, light as u8)
}
fn existing_key(s: &Controller, cfg: &services::Prefs, light: bool) -> String {
    // When two legacy presets differ, keep the one visible at migration.
    // Never overwrite the other saved preset on a mere theme switch.
    let light = cfg.original_wall_light.unwrap_or(light);
    let own = scope(s, light);
    if cfg.wallpapers.contains_key(&own) || cfg.local_overlays.contains_key(&own) {
        return own;
    }
    let other = scope(s, !light);
    if cfg.wallpapers.contains_key(&other) || cfg.local_overlays.contains_key(&other) {
        other
    } else {
        own
    }
}
macro_rules! masks {
    ($index:literal) => {
        [
            include_bytes!(concat!(env!("OUT_DIR"), "/mask-", $index, "-256.png")) as &[u8],
            include_bytes!(concat!(env!("OUT_DIR"), "/mask-", $index, "-640.png")) as &[u8],
            include_bytes!(concat!(env!("OUT_DIR"), "/mask-", $index, "-1280.png")) as &[u8],
        ]
    };
}
const MASKS: [[&[u8]; 3]; 6] = [
    masks!("0"),
    masks!("1"),
    masks!("2"),
    masks!("3"),
    masks!("4"),
    masks!("5"),
];
fn read_photo(path: &Path) -> Option<ColorImage> {
    use image::{ImageFormat, ImageReader};
    use std::io::{Cursor, Read};
    matterflow::files::local(path).ok()?;
    let meta = path.symlink_metadata().ok()?;
    const MAX: u64 = 32 * 1024 * 1024;
    if !meta.is_file() || meta.len() > MAX || meta.len() == 0 {
        return None;
    }
    let mut file = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX + 1)
        .read_to_end(&mut file)
        .ok()?;
    if file.len() > MAX as usize {
        return None;
    }
    let kind = image::guess_format(&file).ok()?;
    if !matches!(
        kind,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return None;
    }
    let reader = || ImageReader::with_format(Cursor::new(&file), kind);
    let (w, h) = reader().into_dimensions().ok()?;
    if w == 0 || h == 0 || w > 32768 || h > 32768 || w.saturating_mul(h) > 36_000_000 {
        return None;
    }
    let mut r = reader();
    let mut limit = image::Limits::default();
    limit.max_alloc = Some(240 * 1024 * 1024);
    r.limits(limit);
    let picture = r.decode().ok()?;
    let fit = if w.max(h) > 3072 {
        picture.thumbnail(3072, 3072)
    } else {
        picture
    };
    let image = fit.into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    ))
}
fn cover(area: Vec2, image: Vec2) -> Rect {
    let scale = (area.x / image.x).max(area.y / image.y);
    Rect::from_center_size(pos2(0.5, 0.5), area / (image * scale))
}
fn gradient(p: &Painter, r: Rect, a: Color32, b: Color32) {
    let mut m = Mesh::default();
    for (pos, c) in [
        (r.left_top(), a),
        (r.right_top(), a),
        (r.right_bottom(), b),
        (r.left_bottom(), b),
    ] {
        m.colored_vertex(pos, c)
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
}
#[derive(Default)]
struct Photo {
    path: Option<PathBuf>,
    job: Option<Receiver<Option<ColorImage>>>,
    texture: Option<TextureHandle>,
    retry: Option<std::time::Instant>,
}
impl Photo {
    fn ensure(&mut self, ui: &Ui, s: &Controller, path: &Path) {
        if self.path.as_deref() != Some(path)
            || self.retry.is_some_and(|t| std::time::Instant::now() >= t)
        {
            let (tx, rx) = mpsc::sync_channel(1);
            let ctx = ui.ctx().clone();
            let file = path.to_owned();
            *self = Self {
                path: Some(file.clone()),
                job: Some(rx),
                retry: None,
                texture: None,
            };
            s.rt.spawn_blocking(move || {
                let data = read_photo(&file);
                if tx.send(data).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Some(im)) => {
                    self.texture = Some(ui.ctx().load_texture(
                        "background-photo",
                        im,
                        TextureOptions::LINEAR,
                    ))
                }
                _ => {
                    let wait = Duration::from_secs(30);
                    self.retry = Some(std::time::Instant::now() + wait);
                    if !s.paused && s.foreground {
                        ui.ctx().request_repaint_after(wait);
                    }
                }
            }
            self.job = None;
        }
    }
}
#[derive(Default)]
pub(super) struct Cache {
    local: appearance::Package,
    recent: std::collections::VecDeque<(u8, usize)>,
    masks: std::collections::HashMap<(u8, usize), TextureHandle>,
    photo: Photo,
    trial: Photo,
    chooser: Option<Receiver<Option<PathBuf>>>,
    mounting: Option<Receiver<Option<Option<bool>>>>,
    mount_result: Option<Option<bool>>,
    edit: Option<Style>,
    owner: String,
}
impl Cache {
    pub(super) fn community<'a>(&self, s: &'a Controller) -> Option<&'a str> {
        let team = self.local.team(s)?;
        // A manually imported package alone cannot advertise an arbitrary channel.
        if self.local.managed() {
            return Some(&team.name);
        }
        let joined = s
            .chat
            .channels
            .iter()
            .any(|c| c.team_id == team.id && c.name == "matterflow");
        joined.then_some(team.name.as_str())
    }
    pub(super) fn offer_default(&self, s: &Controller, cfg: &services::Prefs, light: bool) -> bool {
        let key = existing_key(s, cfg, light);
        self.local.managed()
            && self.local.team(s).is_some()
            && !cfg.wallpapers.contains_key(&key)
            && !cfg.local_overlays.contains_key(&key)
    }
    pub(super) fn decline_default(&self, s: &Controller, cfg: &mut services::Prefs) {
        for light in [false, true] {
            if self.offer_default(s, cfg, light) {
                cfg.wallpapers
                    .insert(scope(s, light), Style::preset(light, 0));
            }
        }
    }
    pub fn cancel(&mut self) {
        self.edit = None;
        self.chooser = None;
        self.mount_result = None;
        self.trial = Default::default();
    }
    fn texture(&mut self, ui: &Ui, index: u8, size: f32) -> TextureId {
        let level = if index == YADRO_INDEX {
            2
        } else if size < 350. {
            0
        } else if size < 825. {
            1
        } else {
            2
        };
        if level > 0 && self.recent.back() != Some(&(index, level)) {
            self.recent.retain(|&key| key != (index, level));
            self.recent.push_back((index, level));
            if self.recent.len() > 3
                && let Some(old) = self.recent.pop_front()
            {
                self.masks.remove(&old);
            }
        }
        self.masks
            .entry((index, level))
            .or_insert_with(|| {
                let mask = image::load_from_memory_with_format(
                    if index == YADRO_INDEX {
                        YADRO
                    } else {
                        MASKS[index as usize][level]
                    },
                    image::ImageFormat::Png,
                )
                .expect("built-in wallpaper mask")
                .into_luma8();
                let pixels = mask
                    .as_raw()
                    .iter()
                    .map(|&a| Color32::from_white_alpha(a))
                    .collect();
                ui.ctx().load_texture(
                    "wallpaper-mask",
                    ColorImage::new([mask.width() as usize, mask.height() as usize], pixels),
                    TextureOptions::LINEAR_REPEAT,
                )
            })
            .id()
    }
    fn paint(
        &mut self,
        ui: &Ui,
        s: &Controller,
        r: Rect,
        style: &Style,
        light: bool,
        preview: f32,
    ) {
        if !r.is_finite() || !r.is_positive() || !ui.is_rect_visible(r) {
            return;
        }
        let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let default = Style::preset(light, 0);
        let mut st = style;
        if st.fill == Fill::Photo {
            if let Some(path) = &st.photo {
                let photo = if preview == 1. || self.photo.path.as_ref() == Some(path) {
                    &mut self.photo
                } else {
                    &mut self.trial
                };
                photo.ensure(ui, s, path);
                if let Some(img) = &photo.texture {
                    painter.rect_filled(r, 0, bg_color());
                    painter.image(
                        img.id(),
                        r,
                        cover(r.size(), img.size_vec2()),
                        Color32::WHITE,
                    );
                    painter.rect_filled(
                        r,
                        0,
                        Color32::from_black_alpha((st.shade.min(100) as u16 * 255 / 100) as u8),
                    );
                    return;
                }
            }
            st = &default;
        }
        // Keep explicit custom colours and photos. Neutralize only the bundled
        // gradients, without writing the derived colours into the saved style.
        let neutral = st.neutral();
        let (start, end) = st.colors();
        let a = color(start);
        let b = if st.fill == Fill::Solid {
            a
        } else {
            color(end)
        };
        gradient(&painter, r, a, b);
        if st.package.is_some() {
            self.local.paint(&painter, r, st, light, preview);
            return;
        }
        if let Some(index) = st
            .pattern
            .filter(|&i| i < YADRO_INDEX || (i == YADRO_INDEX && !YADRO.is_empty()))
            && st.opacity != 0
        {
            let ppp = ui.ctx().pixels_per_point();
            let pixels = (512. * st.scale.clamp(60, 160) as f32 / 100. * ppp * preview)
                .round()
                .max(1.);
            let id = self.texture(ui, index, if preview < 0.5 { 256. } else { pixels });
            let aspect = if index == YADRO_INDEX { 1.5 } else { 1. };
            let uv = Rect::from_min_size(
                Pos2::ZERO,
                vec2(r.width(), r.height() * aspect) * (ppp / pixels),
            );
            let tint = (if neutral {
                dim_color()
            } else {
                color(rgb(palette(index, light)[2]))
            })
            .gamma_multiply(st.opacity.min(35) as f32 / 100.);
            painter.image(id, r, uv, tint);
        }
    }
    fn resolve(&self, cfg: &services::Prefs, key: &str, light: bool) -> Option<Style> {
        if let Some(st) = cfg
            .local_overlays
            .get(key)
            .filter(|st| self.local.available(st))
        {
            return Some(st.clone());
        }
        if let Some(st) = cfg
            .wallpapers
            .get(key)
            .filter(|st| st.package.is_none() || self.local.available(st))
        {
            return Some(st.clone());
        }
        if self.local.managed()
            && !cfg.local_overlays.contains_key(key)
            && !cfg.wallpapers.contains_key(key)
        {
            return self
                .local
                .choice(light, Lang(false))
                .map(|(_, style)| style);
        }
        None
    }
    fn selected(&self, cfg: &services::Prefs, key: &str, light: bool) -> Option<Style> {
        let mut style = self.resolve(cfg, key, light)?.for_palette(light);
        if style.manual == Some(false)
            && self.local.available(&style)
            && let Some((_, base)) = self.local.choice(light, Lang(false))
        {
            style.opacity = base.opacity;
        }
        Some(style)
    }
    fn apply(&self, cfg: &mut services::Prefs, s: &Controller, st: &Style) {
        for palette in [false, true] {
            let key = scope(s, palette);
            let mut choice = st.for_palette(palette);
            if self.local.available(st) {
                if st.manual == Some(false)
                    && let Some((_, base)) = self.local.choice(palette, Lang(false))
                {
                    choice.opacity = base.opacity;
                }
                cfg.local_overlays.insert(key, choice);
            } else {
                cfg.local_overlays.remove(&key);
                cfg.wallpapers.insert(key, choice);
            }
        }
    }
    pub fn feed(&mut self, ui: &Ui, s: &Controller, cfg: &services::Prefs, light: bool) {
        let r = ui.available_rect_before_wrap();
        let key = existing_key(s, cfg, light);
        let explicit = cfg.wallpapers.contains_key(&key) || cfg.local_overlays.contains_key(&key);
        self.local.sync(
            ui,
            s,
            cfg.local_overlays.contains_key(&key)
                || cfg
                    .wallpapers
                    .get(&key)
                    .is_some_and(|v| v.package.is_some()),
        );
        let style = self.selected(cfg, &key, light);
        if cfg.classic && !explicit && style.is_none() {
            ui.painter().rect_filled(r, 0, bg_color());
            return;
        }
        let style = style.unwrap_or_else(|| Style::preset(light, 0));
        if style.fill != Fill::Photo && self.edit.is_none() {
            self.photo = Default::default();
        }
        self.paint(ui, s, r, &style, light, 1.);
        if cfg.classic {
            // Classic text sits directly on the wallpaper. Keep it legible on a
            // bright photo or an arbitrary manually chosen fill.
            let user_fill = style.fill != Fill::Gradient
                || !COLORS.iter().any(|pair| {
                    let [a, b, _] = pair[light as usize];
                    style.start == rgb(a) && style.end == rgb(b)
                });
            let shade = if user_fill {
                0.80
            } else if style.opacity > 12 {
                0.32
            } else {
                0.
            };
            if shade > 0. {
                ui.painter()
                    .rect_filled(r, 0, bg_color().gamma_multiply(shade));
            }
        }
    }

    pub fn settings(
        &mut self,
        ui: &mut Ui,
        s: &Controller,
        cfg: &mut services::Prefs,
        light: bool,
        l: Lang,
    ) -> bool {
        let key = existing_key(s, cfg, light);
        let t = |a, b| l.t(a, b);
        let owner = scope(s, light);
        if owner != self.owner {
            self.cancel();
            self.owner = owner;
        }
        let preset = Style::preset(light, 0);
        if let Some(rx) = &self.mounting
            && let Ok(r) = rx.try_recv()
        {
            self.mounting = None;
            self.mount_result = r;
            if r.is_some_and(|s| s.is_some()) {
                self.edit = None;
            }
        }
        self.local.sync(ui, s, true);
        let editing = self.edit.is_some();
        let mut st = self
            .edit
            .take()
            .filter(|v| v.package.is_none() || self.local.available(v))
            .or_else(|| self.selected(cfg, &key, light))
            .unwrap_or_else(|| preset.clone());
        if let Some(rx) = &self.chooser
            && let Ok(choice) = rx.try_recv()
        {
            self.chooser = None;
            if let Some(path) = choice {
                st.package = None;
                if self.photo.path.as_ref() == Some(&path) && self.photo.texture.is_none() {
                    self.photo = Default::default();
                }
                st.photo = Some(path);
                st.fill = Fill::Photo;
                self.trial = Default::default();
            }
        }
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, 119.), Sense::hover());
        self.paint(ui, s, r, &st, light, 0.65);
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        for (i, text) in [
            t("Во сколько встреча?", "When do we meet?"),
            t("В 11:00. До встречи!", "At 11. See you there!"),
        ]
        .iter()
        .enumerate()
        {
            let g = p.layout_no_wrap(text.to_string(), font(14.), txt_color());
            let b = Rect::from_min_size(
                pos2(
                    if i == 0 {
                        r.left() + 12.
                    } else {
                        r.right() - g.size().x - 36.
                    },
                    r.top() + 16. + i as f32 * 49.,
                ),
                vec2(g.size().x + 24., 36.),
            );
            p.rect_filled(
                b,
                12,
                if i == 0 {
                    feed::incoming()
                } else {
                    feed::outgoing()
                },
            );
            p.galley(
                b.left_center() + vec2(12., -g.size().y * 0.5),
                g,
                txt_color(),
            );
        }
        let missing = cfg
            .local_overlays
            .get(&key)
            .or_else(|| cfg.wallpapers.get(&key))
            .is_some_and(|v| v.package.is_some() && !self.local.available(v));
        if missing && !self.local.waiting() {
            ui.label(small(t(
                "Сохранённый пакет недоступен. Проверьте подключение пакета для этого аккаунта.",
                "Saved package unavailable. Check this account’s local package.",
            )));
        }
        if let Some((name, mut sample)) = self.local.choice(light, l) {
            let active = self.local.available(&st);
            let (tile, b) = ui.allocate_exact_size(vec2(w, 49.), Sense::click());
            let normal = sample.opacity;
            sample.opacity = 32;
            self.paint(ui, s, tile, &sample, light, 0.36);
            sample.opacity = normal;
            let p = ui.painter().with_clip_rect(tile.intersect(ui.clip_rect()));
            p.rect_stroke(
                tile,
                0,
                Stroke::new(
                    if active { 2_f32 } else { 1_f32 },
                    if active || b.hovered() {
                        acc_color()
                    } else {
                        line_color()
                    },
                ),
                StrokeKind::Inside,
            );
            let label = p.layout_no_wrap(name.clone(), semibold(14.), txt_color());
            let badge = Rect::from_min_size(
                tile.left_top() + vec2(9., 10.),
                vec2((label.size().x + 20.).min(w - 52.), 29.),
            );
            p.rect_filled(
                badge,
                7,
                if active {
                    selected_color()
                } else {
                    field_color()
                },
            );
            truncated(
                ui,
                badge.left_center() + vec2(10., 0.),
                &name,
                semibold(14.),
                txt_color(),
                badge.width() - 18.,
            );
            if active {
                mark(
                    ui,
                    tile.right_center() - vec2(21., 0.),
                    "check",
                    18.,
                    acc_color(),
                );
            }
            qa_rect(ui, s, "qa_local_mask", tile);
            if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                st = sample;
            }
        } else if self.local.waiting() {
            ui.label(small(t(
                "Проверяем локальное оформление…",
                "Checking local appearance…",
            )));
        }
        let labels = [
            t("На связи", "Connected"),
            t("Космос", "Space"),
            t("Рельеф", "Terrain"),
            t("Техника", "Tech"),
            t("Котики", "Cats"),
            t("Природа", "Nature"),
            "YADRO",
        ];
        ui.add_space(4.);
        let count = YADRO_INDEX + u8::from(!YADRO.is_empty());
        for first in (0..count).step_by(3) {
            ui.horizontal(|ui| {
                let columns = (count - first).min(3);
                let width = ((w - ui.spacing().item_spacing.x * (columns - 1) as f32)
                    / columns as f32)
                    .floor();
                for index in first..first + columns {
                    let mut sample = Style::preset(light, index);
                    sample.opacity = 32;
                    let (tile, b) = ui.allocate_exact_size(vec2(width, 69.), Sense::click());
                    self.paint(ui, s, tile, &sample, light, 0.36);
                    let active = st.fill != Fill::Photo && st.pattern == Some(index);
                    let painter = ui.painter();
                    let label = labels[index as usize];
                    let width = painter
                        .layout_no_wrap(label.into(), semibold(12.), txt_color())
                        .size()
                        .x
                        + 16.;
                    let badge = Rect::from_min_size(
                        tile.left_bottom() + vec2(5., -27.),
                        vec2(width.min(tile.width() - 9.), 22.),
                    );
                    painter.rect_filled(
                        badge,
                        7,
                        if active {
                            selected_color()
                        } else {
                            field_color()
                        },
                    );
                    painter.text(
                        badge.center(),
                        Align2::CENTER_CENTER,
                        label,
                        semibold(12.),
                        txt_color(),
                    );
                    painter.rect_stroke(
                        tile,
                        0,
                        Stroke::new(
                            if active { 2.0_f32 } else { 1.0_f32 },
                            if active || b.hovered() {
                                acc_color()
                            } else {
                                line_color()
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    if index == 4 {
                        qa_rect(ui, s, "qa_cats", tile);
                    }
                    if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        st = Style::preset(light, index);
                    }
                }
            });
        }
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(
                    st.pattern.is_none() && st.package.is_none() && st.fill != Fill::Photo,
                    t("Без узора", "No pattern"),
                )
                .clicked()
            {
                st.package = None;
                st.pattern = None;
                st.photo = None;
                if st.fill == Fill::Photo {
                    st.fill = Fill::Gradient
                }
            }
            if ui
                .selectable_label(st.fill == Fill::Solid, t("Один цвет", "Solid"))
                .clicked()
            {
                st.fill = Fill::Solid;
                st.photo = None;
            }
            if ui
                .selectable_label(st.fill == Fill::Gradient, t("Градиент", "Gradient"))
                .clicked()
            {
                st.fill = Fill::Gradient;
                st.photo = None;
            }
            if ui
                .add_enabled(
                    self.chooser.is_none(),
                    button(t("Из файла…", "Choose file…")),
                )
                .clicked()
            {
                let (tx, rx) = mpsc::sync_channel(1);
                self.chooser = Some(rx);
                let ctx = ui.ctx().clone();
                s.rt.spawn_blocking(move || {
                    let file = rfd::FileDialog::new()
                        .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
                        .pick_file();
                    if tx.send(file).is_ok() {
                        ctx.request_repaint();
                    }
                });
            }
        });
        if ui.add_enabled(self.mounting.is_none(),button(t("Подключить пакет","Connect package"))).on_hover_text(t("Выберите appearance.json из распакованной папки. Прежняя папка сохранится рядом как резервная копия.","Choose appearance.json from the extracted folder. The previous folder will be backed up.")).clicked(){
        let (tx,rx)=mpsc::sync_channel(1);self.mounting=Some(rx);
        let ctx=ui.ctx().clone();let base=s.api.as_ref().map(|a|a.base.clone()).unwrap_or_default();
        s.rt.spawn_blocking(move||{let r=appearance::choose(&base);if tx.send(r).is_ok(){ctx.request_repaint();}});
        }
        match self.mount_result {
            Some(None) => {
                ui.colored_label(bad_color(),t("Не удалось подключить. Проверьте формат, размеры, SHA-256 и доступ к папке.","Check package format, dimensions, SHA-256 and folder access."));
            }
            Some(Some(true)) => {
                ui.colored_label(ok_color(), t("Пакет подключён", "Package connected"));
            }
            _ if self.local.mismatch() || self.mount_result == Some(Some(false)) => {
                ui.label(small(t("Адрес пакета отличается от адреса активного профиля. Проверьте сервер, порт и базовый путь.","This package is for another profile. Check the server, port and base path.")));
            }
            _ => {}
        }
        let mut valid = self.chooser.is_none() && self.mounting.is_none() && !self.local.waiting();
        if st.fill == Fill::Photo {
            let photo = if self.photo.path == st.photo {
                &self.photo
            } else {
                &self.trial
            };
            valid &= st.photo.is_some() && photo.path == st.photo && photo.texture.is_some();
            if !valid && photo.job.is_none() {
                ui.colored_label(
                    bad_color(),
                    t(
                        "Файл недоступен. Выберите PNG, JPEG или WebP до 32 МиБ и 36 Мп.",
                        "Choose an available PNG, JPEG or WebP up to 32 MiB and 36 MP.",
                    ),
                );
            }
            ui.add(
                Slider::new(&mut st.shade, 0..=100)
                    .suffix("%")
                    .text(t("Затемнение", "Dimming")),
            );
        } else {
            ui.horizontal(|ui| {
                ui.label(small(t("Заливка", "Fill")));
                let (mut start, mut end) = st.colors();
                let mut changed = ui.color_edit_button_srgb(&mut start).changed();
                if st.fill == Fill::Gradient {
                    ui.label("→");
                    changed |= ui.color_edit_button_srgb(&mut end).changed();
                }
                if changed {
                    st.start = start;
                    st.end = end;
                }
            });
            if st.pattern.is_some() || st.package.is_some() {
                if ui
                    .add(
                        Slider::new(&mut st.opacity, 0..=35)
                            .suffix("%")
                            .text(t("Заметность", "Opacity")),
                    )
                    .changed()
                {
                    st.manual = Some(true);
                }
                ui.add(
                    Slider::new(&mut st.scale, 60..=160)
                        .suffix("%")
                        .text(t("Размер", "Scale")),
                );
            }
        }
        ui.separator();
        let mut leave = false;
        ui.horizontal_wrapped(|ui| {
            let reset = ui.button(t("Сбросить", "Reset"));
            qa_rect(ui, s, "qa_wall_reset", reset.rect);
            if reset.clicked() {
                st = preset;
            }
            let cancel = ui.add(button(t("Отмена", "Cancel")));
            qa_rect(ui, s, "qa_wall_cancel", cancel.rect);
            if cancel.clicked() {
                leave = true;
            }
            let apply = ui.add_enabled(valid, primary(t("Применить", "Apply")));
            qa_rect(ui, s, "qa_wall_apply", apply.rect);
            if apply.clicked() {
                if st.fill == Fill::Photo && self.trial.path == st.photo {
                    self.photo = std::mem::take(&mut self.trial);
                }
                self.apply(cfg, s, &st);
                leave = true;
            }
        });
        if leave {
            self.cancel();
        } else {
            if editing || !self.local.waiting() {
                self.edit = Some(st);
            }
        }
        leave
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wall22_missing_overlay_and_graphite_never_overwrite_an_explicit_choice() {
        let mut cfg = services::Prefs::default();
        let mut selected = Style::preset(false, 4);
        selected.opacity = 0;
        selected.manual = Some(true);
        cfg.wallpapers.insert("scope".into(), selected.clone());
        let mut overlay = Style::preset(false, 0);
        overlay.package = Some("missing".into());
        overlay.pattern = None;
        cfg.local_overlays.insert("scope".into(), overlay);
        let wall = Cache::default();
        assert!(wall.resolve(&cfg, "other", false).is_none());
        let style = wall.resolve(&cfg, "scope", false).unwrap();
        assert!(style == selected);
        graphite::replace(Some(5));
        assert_eq!(Style::preset(false, 0).colors(), ([18; 3], [18; 3]));
        assert_eq!(style.colors(), (selected.start, selected.end));
        let mut custom = style.clone();
        custom.start = [11, 20, 19];
        assert_eq!(custom.colors().0, custom.start);
        graphite::replace(None);
        assert_eq!(style.colors(), (selected.start, selected.end));
        assert_eq!(
            cfg.local_overlays["scope"].package.as_deref(),
            Some("missing")
        );
    }
    #[test]
    fn wall22_cross_palette_selection_is_account_scoped() {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.state.chat.dm_scope = "account".into();
        let mut cfg = services::Prefs::default();
        let cache = Cache::default();
        let mut photo = Style::preset(true, 0);
        photo.photo = Some(PathBuf::from("sample.png"));
        photo.fill = Fill::Photo;
        cfg.wallpapers.insert(scope(&a.state, true), photo.clone());
        let key = existing_key(&a.state, &cfg, false);
        assert!(cache.selected(&cfg, &key, false).unwrap().photo == photo.photo);
        cfg.wallpapers
            .insert(scope(&a.state, false), Style::preset(false, 1));
        cfg.original_wall_light = Some(true);
        for light in [false, true] {
            let key = existing_key(&a.state, &cfg, light);
            assert!(cache.selected(&cfg, &key, light).unwrap().photo == photo.photo);
        }
        let mut new = Style::preset(false, 3);
        new.manual = Some(true);
        new.opacity = 22;
        cache.apply(&mut cfg, &a.state, &new);
        for light in [false, true] {
            let s = cache
                .selected(&cfg, &scope(&a.state, light), light)
                .unwrap();
            assert_eq!(s.pattern, Some(3));
            assert_eq!(s.opacity, 22);
            assert_eq!(s.start, Style::preset(light, 3).start);
        }
        a.state.chat.dm_scope = "different".into();
        assert!(
            cache
                .selected(&cfg, &existing_key(&a.state, &cfg, false), false)
                .is_none()
        );
    }
    #[test]
    fn wall22_retry_missing_photo() {
        let ctx = Context::default();
        let a = App::new(&ctx, false);
        let path = std::env::temp_dir().join(format!("mf-photo-{}.png", rand::random::<u64>()));
        let mut photo = Photo::default();
        for present in [false, true] {
            if present {
                std::fs::write(&path, MASKS[2][0]).unwrap();
                photo.retry = Some(std::time::Instant::now());
            }
            let start = std::time::Instant::now();
            loop {
                let _ = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| photo.ensure(ui, &a.state, &path));
                });
                if photo.job.is_none() {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(3));
                std::thread::sleep(Duration::from_millis(5));
            }
            if present {
                std::fs::remove_file(&path).unwrap();
            }
            assert_eq!(photo.texture.is_some(), present);
            assert_eq!(photo.retry.is_some(), !present);
        }
    }
    #[test]
    fn bundled_yadro_matches_android() {
        if YADRO.is_empty() {
            return;
        }
        use sha2::{Digest, Sha256};
        let mask = image::load_from_memory(YADRO).unwrap().into_luma8();
        assert_eq!(mask.dimensions(), (1536, 1024));
        assert_eq!(
            format!("{:x}", Sha256::digest(mask.as_raw())),
            "97835ff5707198bacf04493692c65c3482e5355d8e88f4bca678f812939f9d0d"
        );
    }
    #[test]
    fn wall22_explicit_background_survives_reload_in_both_layouts() {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        a.state.chat.dm_scope = "fixture".into();
        for index in [4, YADRO_INDEX] {
            if index == YADRO_INDEX && YADRO.is_empty() {
                continue;
            }
            for light in [false, true] {
                for classic in [true, false] {
                    let mut cfg = services::Prefs::default();
                    cfg.classic = classic;
                    let key = scope(&a.state, light);
                    cfg.wallpapers.insert(key, Style::preset(light, index));
                    let saved = serde_json::to_vec(&cfg).unwrap();
                    let restored =
                        services::Services::new(serde_json::from_slice(&saved).unwrap(), true);
                    let mut wall = Cache::default();
                    let _ = ctx.run(RawInput::default(), |ctx| {
                        CentralPanel::default()
                            .show(ctx, |ui| wall.feed(ui, &a.state, &restored.cfg, light));
                    });
                    assert!(
                        wall.masks.keys().any(|(i, _)| *i == index),
                        "missing chosen texture, classic={classic}, light={light}"
                    );
                }
            }
        }
    }
    #[test]
    fn automatic_opacity_is_migrated_once() {
        for light in [true, false] {
            for i in 0..6 {
                let mut style = Style::preset(light, i);
                assert_eq!(style.opacity, if light { 5 } else { 7 });
                style.manual = None;
                style.opacity = if light { 11 } else { 15 };
                style.migrate(light);
                assert_eq!(style.opacity, if light { 5 } else { 7 });
                style.manual = Some(true);
                style.opacity = 17;
                style.migrate(light);
                assert_eq!(style.opacity, 17);
            }
        }
    }
    #[test]
    fn wallpaper_masks_presets_fit_and_persistence() {
        for (i, levels) in MASKS.iter().enumerate() {
            for (n, data) in levels.iter().enumerate() {
                let mask = image::load_from_memory(data).unwrap().into_luma8();
                assert_eq!(mask.width(), [256, 640, 1280][n]);
                assert_eq!(mask.width(), mask.height());
                assert!(mask.as_raw().iter().any(|a| *a > 100) && mask.as_raw().contains(&0));
            }
            let st = Style::preset(false, i as u8);
            assert_eq!(st.opacity, 7);
            assert_eq!(Style::preset(true, i as u8).opacity, 5);
            assert!(
                serde_json::from_slice::<Style>(&serde_json::to_vec(&st).unwrap()).unwrap() == st
            );
        }
        let uv = cover(vec2(400., 400.), vec2(800., 400.));
        assert_eq!(uv.width(), 0.5);
        assert_eq!(uv.height(), 1.);
        assert!(read_photo(Path::new("not-a-photo")).is_none());
    }
}
