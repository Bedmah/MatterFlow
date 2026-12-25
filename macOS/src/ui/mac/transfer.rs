use super::*;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
struct Batch {
    api: matterflow::api::Api,
    items: Vec<FileInfo>,
    runtime: tokio::runtime::Handle,
    cancelled: AtomicBool,
    failed: AtomicBool,
    bytes: AtomicU64,
    ctx: Context,
}
unsafe extern "C" {
    fn mf_export(tasks: *const *const c_void, names: *const *const c_char, count: usize) -> bool;
    fn mf_pointer(xy: *mut f32) -> bool;
}
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_save_promised(
    task: *const Batch,
    index: usize,
    path: *const c_char,
) -> bool {
    // AppKit runs its promise delegate on a dedicated NSOperationQueue.
    let batch = unsafe { &*task };
    let Some(file) = batch.items.get(index) else {
        return false;
    };
    if path.is_null() || batch.cancelled.load(Ordering::Acquire) {
        return false;
    }
    use std::os::unix::ffi::OsStrExt;
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(
        unsafe { CStr::from_ptr(path) }.to_bytes(),
    ));
    let ok=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||batch.runtime.block_on(async{
 let download=batch.api.download_path(file,path,|n,_|{batch.bytes.store(n,Ordering::Relaxed);batch.ctx.request_repaint();});
 tokio::pin!(download);
 loop{tokio::select!{
 result=&mut download=>return result.is_ok(),
 _=tokio::time::sleep(Duration::from_millis(100))=>if batch.cancelled.load(Ordering::Acquire){return false}
 }}
 }))).unwrap_or(false);
    if !ok {
        batch.failed.store(true, Ordering::Release);
    }
    batch.ctx.request_repaint();
    ok
}
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_drop_promise(task: *const Batch) {
    unsafe { drop(Arc::from_raw(task)) }
}
#[derive(Default)]
pub(crate) struct Transfer(Option<Arc<Batch>>);
impl Transfer {
    pub fn busy(&self) -> bool { self.0.is_some() }
    pub fn cancel(&mut self) {
        if let Some(batch) = self.0.take() {
            batch.cancelled.store(true, Ordering::Release);
        }
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.cancel()
    }
}
pub fn start(s: &mut Controller, items: Vec<FileInfo>, ctx: &Context) {
    let Some(api) = s.api.clone() else { return };
    if items.is_empty() || items.len() > 10 {
        return;
    }
    let names: Vec<_> = items
        .iter()
        .map(|f| CString::new(matterflow::files::safe_name(&f.name)).unwrap())
        .collect();
    let ptrs: Vec<_> = names.iter().map(|v| v.as_ptr()).collect();
    let batch = Arc::new(Batch {
        api,
        items,
        runtime: s.rt.handle().clone(),
        cancelled: false.into(),
        failed: false.into(),
        bytes: 0.into(),
        ctx: ctx.clone(),
    });
    let tasks: Vec<_> = names
        .iter()
        .map(|_| Arc::into_raw(batch.clone()).cast())
        .collect();
    // Each delegate owns one strong reference even when AppKit cancels the drag.
    if unsafe { mf_export(tasks.as_ptr(), ptrs.as_ptr(), names.len()) } {
        s.transfer.cancel();
        s.transfer.0 = Some(batch);
    } else if batch.items.len() == 1 {
        s.download(batch.items[0].clone())
    }
}
pub fn progress(ctx: &Context, s: &mut Controller) {
    let Some(batch) = s.transfer.0.as_ref() else {
        return;
    };
    if batch.failed.swap(false, Ordering::AcqRel) {
        s.error = Some(Error::LocalFile)
    }
    if Arc::strong_count(batch) == 1 {
        s.transfer.0 = None;
        return;
    }
    let n = batch.bytes.load(Ordering::Relaxed);
    if n > 0 {
        let mut cancel = false;
        egui::Window::new("Finder")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("{:.1} MB", n as f64 / 1048576.));
                cancel = ui.button("Отменить").clicked();
            });
        if cancel {
            s.transfer.cancel()
        }
    }
}
pub fn incoming(ctx: &Context, s: &mut Controller, slot: &str, zone: super::Rect) {
    use super::*;
    let id = Id::new(("file-target", ctx.viewport_id(), s.serial_session, slot));
    let (hover, drop, _origin) = ctx.input(|i| {
        (
            !i.raw.hovered_files.is_empty(),
            !i.raw.dropped_files.is_empty(),
            i.viewport().inner_rect.map(|r| r.min),
        )
    });
    if !hover && !drop {
        return;
    }

    let mut xy = [0.; 2];
    let Some(cursor) = ctx.pointer_latest_pos().or_else(|| {
        unsafe { mf_pointer(xy.as_mut_ptr()) }.then(|| pos2(xy[0], xy[1]) / ctx.pixels_per_point())
    }) else {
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
