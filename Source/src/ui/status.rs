use super::*;
use crate::controller::Chat;
use jiff::{Timestamp, Zoned};
use matterflow::status::{self, Editor, Status};

#[allow(clippy::too_many_arguments)]
pub(super) fn name(
    ui: &Ui,
    m: &mut media::Media,
    c: &Chat,
    user: Option<&User>,
    l: Lang,
    at: Pos2,
    label: &str,
    f: FontId,
    color: Color32,
    width: f32,
) {
    draw(
        ui,
        m,
        &c.extra.cfg,
        &c.extra.emoji,
        user,
        l,
        at,
        label,
        f,
        color,
        width,
    )
}
#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    ui: &Ui,
    m: &mut media::Media,
    cfg: &serde_json::Value,
    list: &[Emoji],
    user: Option<&User>,
    l: Lang,
    at: Pos2,
    label: &str,
    f: FontId,
    color: Color32,
    width: f32,
) {
    if !ui.is_rect_visible(place(at.x, at.y - 12., width.max(1.), 24.)) {
        return;
    }
    let now = Timestamp::now();
    let Some((u, s)) = user
        .filter(|_| width >= 28. && status::enabled(cfg))
        .and_then(|u| Some((u, Status::read(u, now)?)))
    else {
        truncated(ui, at, label, f, color, width);
        return;
    };
    if let Some(end) = s.end {
        let nanos = (end.as_nanosecond() - now.as_nanosecond()).clamp(1, 86_400_000_000_000);
        ui.ctx()
            .request_repaint_after(Duration::from_nanos(nanos as u64));
    }
    let mut job = egui::text::LayoutJob::simple_singleline(label.into(), f, color);
    job.wrap.max_width = width - 20.;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let center = at + vec2(g.size().x.min(width - 20.) + 12., 0.);
    ui.painter()
        .galley(at - vec2(0., g.size().y * 0.5), g, color);
    let rect = Rect::from_center_size(center, Vec2::splat(16.));
    let id = ui.next_auto_id().with(("profile_status", &u.id));
    let r = ui.interact(rect, id, Sense::focusable_noninteractive());
    popup::paint_emoji(ui, m, list, &s.emoji, center, 16., true);
    #[cfg(feature = "lab")]
    if s.emoji == "qa_beach" && at.x < 300. {
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("qa_beach"), rect));
    }
    if r.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.),
            4,
            Stroke::new(1_f32, acc_color()),
            StrokeKind::Outside,
        );
    }
    if (ui.rect_contains_pointer(rect) || r.has_focus())
        && ui.input(|i| i.smooth_scroll_delta == Vec2::ZERO && i.raw_scroll_delta == Vec2::ZERO)
    {
        Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id.with("hint"), rect).show(|ui| {
            #[cfg(feature = "lab")]
            if s.emoji == "qa_beach" {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new("qa_hint"), true));
            }
            ui.set_max_width(282.);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(34.), Sense::hover());
                popup::paint_emoji(ui, m, list, &s.emoji, r.center(), 32., true);
                if !s.text.trim().is_empty() || s.end.is_some() {
                    ui.vertical(|ui| {
                        if !s.text.trim().is_empty() {
                            ui.add(Label::new(title(&s.text, 15.)).wrap());
                        }
                        if let Some(end) = s.end {
                            ui.label(small(status::until(end, &Zoned::now(), l.0)));
                        }
                    });
                }
            });
        });
    }
}
pub(super) fn editor(
    ui: &mut Ui,
    l: Lang,
    e: &mut Editor,
    user: &User,
    media: &mut media::Media,
    list: &[Emoji],
    picker: &mut Option<String>,
) -> Option<Command> {
    let t = |a, b| l.t(a, b);
    ui.label(small(t("Свой статус", "Custom status")));
    ui.horizontal(|ui| {
        let (r, b) = ui.allocate_exact_size(Vec2::splat(38.), Sense::click());
        ui.painter().rect_filled(
            r,
            10,
            if b.hovered() {
                selected_color()
            } else {
                field_color()
            },
        );
        let key = if e.icon.is_empty() {
            "speech_balloon"
        } else {
            &e.icon
        };
        popup::paint_emoji(ui, media, list, key, r.center(), 26., true);
        b.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                t("Выбрать эмодзи", "Choose emoji"),
            )
        });
        if b.on_hover_text(t("Выбрать эмодзи", "Choose emoji"))
            .clicked()
        {
            *picker = Some("status/".into())
        }
        e.dirty |= ui
            .add(
                TextEdit::singleline(&mut e.text)
                    .desired_width(ui.available_width())
                    .hint_text(t("Текст статуса", "Status text"))
                    .char_limit(100),
            )
            .changed();
    });
    let old = (e.duration, e.date.clone(), e.time.clone());
    let choices = [
        t("Не очищать", "Don't clear"),
        t("30 минут", "30 minutes"),
        t("1 час", "1 hour"),
        t("4 часа", "4 hours"),
        t("До конца дня", "Today"),
        t("До конца недели", "This week"),
        t("Дата и время", "Date and time"),
    ];
    ComboBox::from_id_salt("expiry")
        .selected_text(choices[e.duration])
        .show_ui(ui, |ui| {
            for (i, key) in choices.iter().enumerate() {
                e.dirty |= ui.selectable_value(&mut e.duration, i, *key).changed()
            }
        });
    let mut custom = None;
    if e.duration == 6 {
        ui.horizontal_wrapped(|ui| {
            e.dirty |= ui
                .add(
                    TextEdit::singleline(&mut e.date)
                        .desired_width(114.)
                        .hint_text("DD.MM.YYYY"),
                )
                .changed();
            e.dirty |= ui
                .add(
                    TextEdit::singleline(&mut e.time)
                        .desired_width(76.)
                        .hint_text("HH:MM"),
                )
                .changed()
        });
        custom = planner::parse(&e.date, &e.time);
    }
    e.expiry_changed |= old.0 != e.duration || old.1 != e.date || old.2 != e.time;
    let v = e.payload(&Zoned::now(), custom);
    if e.duration == 6 && custom.is_none_or(|t| t <= Timestamp::now().as_millisecond()) {
        ui.colored_label(
            bad_color(),
            t(
                "Укажите будущую дату и местное время",
                "Choose a future local time",
            ),
        );
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(v.is_some(), primary(t("Сохранить", "Save")))
            .clicked()
        {
            return Some(Command::Custom(v));
        }
        if e.dirty && ui.add(button(t("Отмена", "Cancel"))).clicked() {
            e.reset(user);
        }
        if ui.add(button(t("Очистить", "Clear"))).clicked() {
            return Some(Command::Custom(None));
        }
        None
    })
    .inner
}
