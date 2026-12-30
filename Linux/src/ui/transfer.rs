use super::*;
pub fn start(s: &mut Controller, items: Vec<FileInfo>, _: &Context) {
    if let Some(file) = items.into_iter().next() {
        s.download(file)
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
    let native = wayland::drag(id, zone);
    let (hover, drop) = native.map_or((hover, drop), |(_, ready)| (!ready, ready));
    if !hover && !drop {
        return;
    }
    let Some(cursor) = native.map(|(pos, _)| pos).or_else(|| ctx.pointer_latest_pos()) else {
        return;
    };
    let active = zone.contains(cursor);
    let enabled = s.chat.extra.cfg["EnableFileAttachments"] != false
        && s.chat.extra.cfg["EnableFileAttachments"] != "false"
        && !s.chat.outbox.contains_key(slot);
    if active && drop {
        let files = if let Some(result) = wayland::take_drop() {
            match result {
                Ok(paths) => paths.into_iter().map(|path| egui::DroppedFile {
                    path: Some(path),
                    ..Default::default()
                }).collect(),
                Err(error) => {
                    s.error = Some(error);
                    return;
                }
            }
        } else {
            ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files))
        };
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
    // The drop handler records filesystem metadata at selection time.
    let dir = std::env::temp_dir().join(format!("mf-drop-{:032x}", rand::random::<u128>()));
    std::fs::create_dir(&dir).unwrap();
    for name in ["Отчёт.txt", "Рисунок.png"] {
        std::fs::write(dir.join(name), name.as_bytes()).unwrap();
    }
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
                    path: Some(dir.join(name)),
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
            assert!(s.chat.attached[slot].iter().all(|file| file.stamp.is_some()));
            assert_eq!(s.chat.drafts.text(slot), "Текст");
            assert!(s.chat.outbox.is_empty());
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
