//! Linux text shaping for complex script runs in the chat. Pango arranges the
//! glyphs. The egui galley keeps the original Unicode text for copying and search.
use super::*;
use egui::text::LayoutJob;
use std::{ffi::c_void, ops::Range, sync::OnceLock};
type Ptr = *mut c_void;
type Release = unsafe extern "C" fn(Ptr);
struct Owned(Ptr, Release);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
fn library() -> Option<&'static libloading::Library> {
    static LIB: OnceLock<Option<libloading::Library>> = OnceLock::new();
    LIB.get_or_init(|| unsafe { libloading::Library::new("libpangocairo-1.0.so.0").ok() })
        .as_ref()
}
fn raster(text: &str, pixels: f64, hits: &[Range<usize>], base: Color32) -> Option<ColorImage> {
    let lib = library()?;
    let emoji = emojis::get(text).is_some();
    // The library stays loaded for the process lifetime. Use a Cairo A8 or ARGB32
    // surface backed by our own buffer and destroy all objects before reading it.
    unsafe {
        macro_rules! sym {
            ($n:ident, $ty:ty) => {
                *lib.get::<$ty>(stringify!($n).as_bytes()).ok()?
            };
        }
        let surface = sym!(
            cairo_image_surface_create_for_data,
            unsafe extern "C" fn(*mut u8, i32, i32, i32, i32) -> Ptr
        );
        let create = sym!(cairo_create, unsafe extern "C" fn(Ptr) -> Ptr);
        let layout = sym!(pango_cairo_create_layout, unsafe extern "C" fn(Ptr) -> Ptr);
        let describe = sym!(
            pango_font_description_from_string,
            unsafe extern "C" fn(*const i8) -> Ptr
        );
        let size = sym!(
            pango_font_description_set_absolute_size,
            unsafe extern "C" fn(Ptr, f64)
        );
        let font = sym!(
            pango_layout_set_font_description,
            unsafe extern "C" fn(Ptr, Ptr)
        );
        let set_text = sym!(
            pango_layout_set_text,
            unsafe extern "C" fn(Ptr, *const i8, i32)
        );
        let measure = sym!(
            pango_layout_get_pixel_size,
            unsafe extern "C" fn(Ptr, *mut i32, *mut i32)
        );
        let show = sym!(pango_cairo_show_layout, unsafe extern "C" fn(Ptr, Ptr));
        let release_surface = sym!(cairo_surface_destroy, Release);
        let release_ctx = sym!(cairo_destroy, Release);
        let release_layout = sym!(g_object_unref, Release);
        let release_font = sym!(pango_font_description_free, Release);
        let mut sample = [0u8; 4];
        let format = if emoji { 0 } else { 2 };
        let probe = Owned(surface(sample.as_mut_ptr(), format, 1, 1, 4), release_surface);
        let ctx = Owned(create(probe.0), release_ctx);
        let line = Owned(layout(ctx.0), release_layout);
        let family = if emoji { c"emoji" } else { c"sans" };
        let desc = Owned(describe(family.as_ptr()), release_font);
        if line.0.is_null() || desc.0.is_null() {
            return None;
        }
        size(desc.0, pixels * 1024.);
        font(line.0, desc.0);
        set_text(line.0, text.as_ptr().cast(), text.len().try_into().ok()?);
        let (mut w, mut h) = (0, 0);
        measure(line.0, &mut w, &mut h);
        if !(1..=4096).contains(&w) || !(1..=192).contains(&h) {
            return None;
        }
        if emoji {
            let unknown = sym!(pango_layout_get_unknown_glyphs_count, unsafe extern "C" fn(Ptr) -> i32);
            if unknown(line.0) != 0 {
                return None;
            }
        }
        let stride = if emoji { w * 4 } else { (w + 3) & !3 };
        let mut bytes = vec![0u8; (stride * h) as usize];
        {
            let out = Owned(
                surface(bytes.as_mut_ptr(), format, w, h, stride),
                release_surface,
            );
            let dst = Owned(create(out.0), release_ctx);
            if emoji {
                // A monochrome fallback should remain legible on either theme.
                let source = sym!(cairo_set_source_rgb, unsafe extern "C" fn(Ptr, f64, f64, f64));
                source(dst.0, 0.48, 0.48, 0.48);
            }
            show(dst.0, line.0);
        }
        // A fallback font (notably Arabic) may include large vertical
        // line gaps. Fit the ink, not those gaps, into the existing row.
        let stride = stride as usize;
        let first = bytes.iter().position(|v| *v != 0)? / stride;
        let last = bytes.iter().rposition(|v| *v != 0)? / stride;
        if emoji {
            // Cairo ARGB32 is native-endian, premultiplied.
            let colors = bytes[first * stride..(last + 1) * stride]
                .chunks_exact(4).map(|p| {
                    let [a, r, g, b] = u32::from_ne_bytes([p[0],p[1],p[2],p[3]]).to_be_bytes();
                    Color32::from_rgba_premultiplied(r, g, b, a)
                }).collect();
            return Some(ColorImage::new([w as usize, last + 1 - first], colors));
        }
        let alpha = bytes[first * stride..(last + 1) * stride]
            .chunks_exact(stride)
            .flat_map(|r| r[..w as usize].iter().copied());
        let dimensions = [w as usize, last + 1 - first];
        if hits.is_empty() {
            return Some(ColorImage::new(dimensions, alpha.map(Color32::from_white_alpha).collect()));
        }
        // Pango reorders mixed-direction runs. A match can cover multiple
        // disjoint visual spans, and RTL rectangles have negative widths.
        let index_to_pos = sym!(
            pango_layout_index_to_pos,
            unsafe extern "C" fn(Ptr, i32, *mut i32)
        );
        let mut selected = vec![false; w as usize];
        for hit in hits {
            for (i, _) in text.get(hit.clone())?.char_indices() {
                let mut pos = [0i32; 4]; // PangoRectangle (x, y, width, height)
                index_to_pos(line.0, (hit.start + i).try_into().ok()?, pos.as_mut_ptr());
                let x = |v: i32| (v as f32 / 1024.).round().clamp(0., w as f32) as usize;
                let (a, b) = (x(pos[0]), x(pos[0] + pos[2]));
                selected[a.min(b)..a.max(b)].fill(true);
            }
        }
        let colors = alpha.enumerate().map(|(i, a)| {
            let opacity = f32::from(a) / 255.;
            if selected[i % w as usize] {
                rich::SEARCH_BACKGROUND.lerp_to_gamma(rich::SEARCH_TEXT, opacity)
            } else {
                base.gamma_multiply(opacity)
            }
        });
        Some(ColorImage::new(dimensions, colors.collect()))
    }
}
fn complex(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{e7f}')
}

// Keep punctuation and Western digits in the surrounding RTL run so Pango
// can resolve their direction. A Latin word or an inline emoji ends the run.
fn run_len(mut chars: impl Iterator<Item = char>) -> usize {
    let Some(first) = chars.next() else { return 0 };
    let rtl = first < '\u{900}';
    let mut end = 1;
    for (n, c) in chars.enumerate() {
        if complex(c) && (c < '\u{900}') == rtl
            || rtl && (c.is_ascii_digit() || matches!(c, '.' | '!' | '?'))
        {
            end = n + 2;
        } else if !(matches!(c, ' ' | '\u{a0}' | '\u{200c}' | '\u{200d}')
            || rtl && matches!(c, ',' | ':' | ';' | '-' | '–' | '—' | '/' | '(' | ')'))
        {
            break;
        }
    }
    end
}
fn candidate(c: char) -> bool {
    complex(c) || matches!(c, '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}')
}

pub(super) fn emoji_texture(ui: &Ui, text: &str) -> Option<TextureHandle> {
    texture(ui, text, 48., &[], Color32::WHITE)
}

fn texture(ui: &Ui, text: &str, px: f32, hits: &[Range<usize>], base: Color32) -> Option<TextureHandle> {
    let emoji = emojis::get(text).is_some();
    type Cache = std::collections::VecDeque<(Id, Option<TextureHandle>)>;
    let id = Id::new(("shaped", text, px.to_bits(), hits, base));
    let cache = ui.data_mut(|d| {
        d.get_temp_mut_or_default::<std::sync::Arc<std::sync::Mutex<Cache>>>(Id::new(
            ("shaped-lines", emoji),
        ))
        .clone()
    });
    let mut cache = cache.lock().ok()?;
    if let Some((_, t)) = cache.iter().find(|(k, _)| *k == id) {
        return t.clone();
    }
    let handle = raster(text, f64::from(px), hits, base).map(|image|
        ui.ctx().load_texture("shaped text", image, TextureOptions::LINEAR));
    if cache.len() >= if emoji { 256 } else { 64 } {
        cache.pop_front();
    }
    cache.push_back((id, handle.clone()));
    handle
}
pub(super) struct Run(Rect, TextureHandle, Color32);
pub(super) fn prepare_message(ui: &Ui, job: &mut LayoutJob, origin: Pos2) -> Vec<Run> {
    prepare_visible(ui, job, Some((origin, None)))
}

pub(super) fn prepare(ui: &Ui, job: &mut LayoutJob) -> Vec<Run> {
    prepare_visible(ui, job, None)
}

fn prepare_visible(ui: &Ui, job: &mut LayoutJob, editor: Option<(Pos2, Option<Pos2>)>) -> Vec<Run> {
    let mut runs = Vec::new();
    if !job.text.chars().any(candidate) {
        return runs;
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job.clone()));
    let searching = job.sections.iter().any(|s| s.format.background == rich::SEARCH_BACKGROUND);
    let mut offset = 0;
    let mut sections = Vec::new();
    let mut hidden = Vec::new();
    let ppp = ui.ctx().pixels_per_point();
    for row in &galley.rows {
        let glyphs = &row.glyphs;
        if let Some((origin, _)) = editor
            && !ui.is_rect_visible(row.rect().translate(origin.to_vec2()))
        {
            offset += glyphs.iter().map(|g| g.chr.len_utf8()).sum::<usize>()
                + usize::from(row.ends_with_newline);
            continue;
        }
        let mut i = 0;
        while i < glyphs.len() {
            let g = &glyphs[i];
            use unicode_segmentation::UnicodeSegmentation;
            let emoji = !complex(g.chr) && candidate(g.chr);
            let cluster = if emoji {
                job.text.get(offset..).and_then(|s| s.graphemes(true).next())
                    .filter(|s| emojis::get(s).is_some())
            } else {
                None
            };
            if !complex(g.chr) && cluster.is_none() {
                offset += g.chr.len_utf8();
                i += 1;
                continue;
            }
            let start = offset;
            let Some(section) = job.sections.iter().find(|s| s.byte_range.contains(&start)) else {
                return Vec::new();
            };
            let count = if let Some(cluster) = cluster {
                let n = cluster.chars().count();
                if i + n > glyphs.len() {
                    offset += g.chr.len_utf8();
                    i += 1;
                    continue;
                }
                n
            } else {
                run_len(glyphs[i..].iter().map(|g| g.chr))
            };
            offset += glyphs[i..i + count]
                .iter()
                .map(|g| g.chr.len_utf8())
                .sum::<usize>();
            i += count;
            let end = offset;
            let last = &glyphs[i - 1];
            let w = last.pos.x + last.advance_width - g.pos.x;
            if w <= 0. || section.format.color == Color32::TRANSPARENT {
                continue;
            }
            // egui provides logical cursor positions. Preserve them while the
            // user edits inside a run rather than mirroring the wrong glyph.
            if let Some((_, Some(caret))) = editor
                && row.rect().y_range().contains(caret.y)
                && caret.x > row.pos.x + g.pos.x + 0.5
                && caret.x < row.pos.x + g.pos.x + w - 0.5
            {
                continue;
            }
            let Some(value) = job.text.get(start..end) else {
                return Vec::new();
            };
            let px = section.format.font_id.size * ppp;
            let mut hits = Vec::new();
            let mut base = section.format.color;
            if searching {
                for s in &job.sections {
                    if s.byte_range.end <= start || s.byte_range.start >= end {
                        continue;
                    }
                    if s.format.background == rich::SEARCH_BACKGROUND {
                        hits.push(s.byte_range.start.max(start) - start..s.byte_range.end.min(end) - start);
                    } else if section.format.background == rich::SEARCH_BACKGROUND {
                        base = s.format.color;
                    }
                }
            }
            // Unhighlighted runs share one white mask across themes.
            let (ink, tint) = if hits.is_empty() { (Color32::WHITE, base) } else { (base, Color32::WHITE) };
            let t = if emoji {
                emoji_texture(ui, value)
            } else {
                texture(ui, value, px, &hits, ink)
            };
            let Some(t) = t else {
                continue;
            };
            let h = row.size.y;
            let natural = t.size_vec2() / ppp;
            let scale = 1f32.min(w / natural.x).min(h / natural.y);
            let rect = Rect::from_min_size(
                row.pos + vec2(g.pos.x, (h - natural.y * scale) * 0.5),
                natural * scale,
            );
            runs.push(Run(rect, t, if emoji { Color32::WHITE } else { tint }));
            hidden.push(start..end);
        }
        if row.ends_with_newline {
            offset += 1
        }
    }
    if runs.is_empty() {
        return runs;
    }
    for mut s in job.sections.drain(..) {
        for range in &hidden {
            if s.byte_range.end <= range.start {
                break;
            }
            if s.byte_range.start >= range.end {
                continue;
            }
            if s.byte_range.start < range.start {
                let mut prefix = s.clone();
                prefix.byte_range.end = range.start;
                sections.push(prefix);
                s.leading_space = 0.;
                s.byte_range.start = range.start;
            }
            let mut part = s.clone();
            part.byte_range.end = part.byte_range.end.min(range.end);
            part.format.color = Color32::TRANSPARENT;
            if part.format.background == rich::SEARCH_BACKGROUND
                && emojis::get(job.text.get(range.clone()).unwrap_or_default()).is_none() {
                part.format.background = Color32::TRANSPARENT;
            }
            s.byte_range.start = part.byte_range.end;
            s.leading_space = 0.;
            sections.push(part);
        }
        if !s.byte_range.is_empty() {
            sections.push(s)
        }
    }
    job.sections = sections;
    runs
}
pub(super) fn paint(ui: &Ui, origin: Pos2, runs: Vec<Run>) {
    for Run(r, t, color) in runs {
        ui.painter().image(
            t.id(),
            r.translate(origin.to_vec2()),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            color,
        );
    }
}
// Only replace the painted copy, never the editable buffer, cursor map,
// selection, clipboard contents or IME state.
pub(super) fn paint_editor(ui: &Ui, out: &egui::text_edit::TextEditOutput, first: usize) {
    if !out.galley.text().chars().any(candidate)
        || out.cursor_range.is_some_and(|r| !r.is_empty())
        || out.response.dragged()
    {
        return;
    }
    let caret = out
        .cursor_range
        .map(|r| out.galley.pos_from_cursor(r.primary).center());
    let mut job = (*out.galley.job).clone();
    let runs = prepare_visible(ui, &mut job, Some((out.galley_pos, caret)));
    if runs.is_empty() {
        return;
    }
    let masked = ui.fonts_mut(|f| f.layout_job(job));
    if masked.rows.len() != out.galley.rows.len() || masked.size() != out.galley.size() {
        return;
    }
    let layer = ui.layer_id();
    let mut replaced = false;
    ui.ctx().graphics_mut(|layers| {
        let Some(list) = layers.get_mut(layer) else {
            return;
        };
        for i in (first..list.next_idx().0).rev() {
            list.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                if let Shape::Text(t) = &mut s.shape
                    && std::sync::Arc::ptr_eq(&out.galley, &t.galley)
                {
                    t.galley = masked.clone();
                    replaced = true;
                }
            });
            if replaced {
                break;
            }
        }
    });
    if replaced {
        paint(ui, out.galley_pos, runs);
    }
}

#[test]
fn directional_runs_keep_digits_and_avoid_neighboring_scripts() {
    for (source, expected) in [
        (
            "مرحبا بالعالم! اختبار 123، البرامج العربية. Latin",
            "مرحبا بالعالم! اختبار 123، البرامج العربية.",
        ),
        ("العربية, 日本語", "العربية"),
        ("שלום עולם 123 🌐", "שלום עולם 123"),
        ("สวัสดีครับ !", "สวัสดีครับ"),
    ] {
        assert_eq!(run_len(source.chars()), expected.chars().count());
    }
    assert!(complex('ก'));
}

#[test]
fn shaped_mask_contains_ink() {
    for s in ["مرحبا بالعالم", "नमस्ते दुनिया", "สวัสดีครับ"]
    {
        let image = raster(s, 20., &[], Color32::WHITE).unwrap();
        assert!(image.pixels.iter().any(|c| c.a() > 0));
    }
}

#[test]
fn rtl_search_highlights_the_visual_digit_positions() {
    let text = "مرحبا 123";
    let digits = text.find("123").unwrap()..text.len();
    let image = raster(text, 23., &[digits], Color32::WHITE).unwrap();
    let width = image.size[0];
    let colored = |x: usize| image.pixels.iter().skip(x).step_by(width).any(|&p| p == rich::SEARCH_BACKGROUND);
    assert!((0..width / 3).any(colored));
    assert!(!(width * 2 / 3..width).any(colored));
}

#[test]
fn editor_shaping_only_replaces_the_painted_copy() {
    let source = "Первая строка\nمرحبا بالعالم! اختبار 123، العربية.\nภาษาไทย";
    let mut body = source.to_owned();
    let ctx = Context::default();
    let rendered = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let out = TextEdit::multiline(&mut body).desired_width(760.).show(ui);
            let mut original = (*out.galley.job).clone();
            assert_eq!(prepare(ui, &mut original).len(), 2);
            assert_eq!(original.text, source);
            paint_editor(ui, &out, 0);
            assert_eq!(out.galley.text(), source);
            assert_eq!(body, source);
        });
    });
    let overlays = rendered.shapes.iter().filter(|s| matches!(&s.shape, Shape::Mesh(_))).count();
    assert!(overlays >= 2, "expected Arabic and Thai glyph masks, got {overlays}");
}

#[test]
#[ignore = "requires a Linux emoji font"]
fn emoji_fallback_preserves_text_after_icon_limit() {
    let image = raster("🙂", 48., &[], Color32::WHITE).unwrap();
    assert!(image.pixels.iter().any(|c| c.a() > 0 && c.r() != c.b()));
    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let mut body = rich::render(&"🙂".repeat(130), 480.);
            assert_eq!(body.icons.len(), 128);
            let before = body.job.text.clone();
            assert_eq!(prepare(ui, &mut body.job).len(), 2);
            assert_eq!(before, body.job.text);
        });
    });
}
