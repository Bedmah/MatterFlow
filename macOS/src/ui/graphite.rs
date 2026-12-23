//! Windows mapping of Android's neutral palette and its independent accent.
use super::*;

pub(super) const SKY: u8 = 5;
thread_local! { static TONE:std::cell::Cell<Option<u8>>=const{std::cell::Cell::new(None)}; }
pub(super) fn current() -> Option<u8> {
    TONE.get()
}
pub(super) fn replace(value: Option<u8>) -> Option<u8> {
    TONE.replace(value.filter(|&i| i < 7))
}
pub(super) fn active() -> bool {
    current().is_some()
}
pub(super) const fn rgb(n: u32) -> Color32 {
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
#[derive(Clone, Copy)]
struct Tone(&'static str, &'static str, u32, u32);
const TONES: [Tone; 7] = [
    Tone("Синий", "Blue", 0x2668d2, 0x7cbcff),
    Tone("Лазурный", "Azure", 0x0075ad, 0x64ceff),
    Tone("Бирюзовый", "Teal", 0x00796f, 0x61d8c2),
    Tone("Индиго", "Indigo", 0x565cc9, 0xa8b1ff),
    Tone("Сливовый", "Plum", 0x8a509c, 0xdeaaf1),
    Tone("Голубой", "Sky", 0x1176b3, 0x6ac4fa),
    Tone("Коралл", "Coral", 0xc64f59, 0xff999b),
];
fn tone(i: u8) -> Tone {
    TONES
        .get(i as usize)
        .copied()
        .unwrap_or(TONES[SKY as usize])
}
pub(super) fn link(i: u8) -> Color32 {
    rgb(tone(i).3)
}
pub(super) fn button_color() -> Color32 {
    current().map_or(BLUE, |i| rgb(tone(i).2))
}
pub(super) fn tinted(i: u8, outgoing: bool) -> Color32 {
    if i == SKY {
        return rgb(if outgoing { 0x1f4359 } else { 0x233642 });
    }
    motion::mix(rgb(0x181818), link(i), if outgoing { 0.21 } else { 0.16 })
}

pub(super) fn picker(
    ui: &mut Ui,
    s: &Controller,
    l: Lang,
    light: &mut bool,
    enabled: &mut bool,
    accent: &mut u8,
) {
    let labels = [
        l.t("Тёмная", "Dark"),
        l.t("Светлая", "Light"),
        l.t("Графит", "Graphite"),
    ];
    let index = if *enabled { 2 } else { usize::from(*light) };
    let width = ui.available_width();
    let cols = if width >= 235. { 3 } else { 1 };
    let w = (width - (cols - 1) as f32 * 6.) / cols as f32;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        for (i, label) in labels.into_iter().enumerate() {
            let selected = index == i;
            let response = ui
                .add_sized(
                    vec2(w.floor(), 34.),
                    Button::new(RichText::new(label).color(if selected {
                        acc_color()
                    } else {
                        txt_color()
                    }))
                    .fill(if selected {
                        selected_color()
                    } else {
                        field_color()
                    })
                    .stroke(if selected {
                        Stroke::new(1_f32, acc_color())
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(9),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            qa_rect(
                ui,
                s,
                ["qa_dark", "qa_light", "qa_graphite"][i],
                response.rect,
            );
            if response.clicked() {
                *light = i == 1;
                *enabled = i == 2;
                ui.ctx().request_repaint();
            }
        }
    });
    if !*enabled {
        return;
    }
    let Tone(ru, en, _, _) = tone(*accent);
    ui.add_space(3.);
    ui.horizontal_wrapped(|ui| {
        ui.label(small(l.t("Цвет акцента", "Accent color")));
        ui.label(RichText::new(l.t(ru, en)).color(link(*accent)).size(14.));
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        let size = ((width - 18.) / 7.).clamp(26., 38.).floor();
        for (i, Tone(ru, en, button, ink)) in TONES.into_iter().enumerate() {
            let chosen = i == *accent as usize;
            let (r, b) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
            let center = r.center();
            #[cfg(test)]
            if i == 2 {
                qa_rect(ui, s, "qa_graphite_teal", r);
            }
            let radius = size / 2. - 5.;
            let hover = motion::level(ui.ctx(), b.id.with("tone"), b.hovered(), true);
            ui.painter().circle_filled(center, radius, rgb(button));
            if chosen || hover > 0. {
                ui.painter().circle_stroke(
                    center,
                    radius + 3.,
                    Stroke::new(
                        1.7_f32,
                        rgb(ink).gamma_multiply(if chosen { 1. } else { hover * 0.65 }),
                    ),
                );
            }
            if chosen {
                mark(ui, center, "check", radius * 1.35, Color32::WHITE);
            }
            b.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    ui.is_enabled(),
                    chosen,
                    l.t(ru, en),
                )
            });
            if b.on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(l.t(ru, en))
                .clicked()
            {
                *accent = i as u8;
                ui.ctx().request_repaint();
            }
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graphite22_click_switch_and_restore() {
        let old: services::Prefs = serde_json::from_str("{}").unwrap();
        assert!(!old.graphite);
        assert_eq!(old.graphite_tone, SKY);
        for width in [228., 300., 490.] {
            let ctx = Context::default();
            let a = App::new(&ctx, false);
            let mut cfg = old.clone();
            let mut light = false;
            let mut draw = |events: Vec<Event>| {
                let _ = ctx.run(
                    RawInput {
                        events,
                        screen_rect: Some(place(0., 0., width, 380.)),
                        ..Default::default()
                    },
                    |ctx| {
                        IS_LIGHT.set(light);
                        replace(cfg.graphite.then_some(cfg.graphite_tone));
                        palette(ctx, light);
                        CentralPanel::default().show(ctx, |ui| {
                            picker(
                                ui,
                                &a.state,
                                a.lang,
                                &mut light,
                                &mut cfg.graphite,
                                &mut cfg.graphite_tone,
                            )
                        });
                    },
                );
                (cfg.graphite, light, cfg.graphite_tone)
            };
            let mut click = |key: &str| {
                for _ in 0..3 {
                    draw(vec![]);
                }
                let rect = ctx.data(|d| d.get_temp::<Rect>(Id::new(key))).unwrap();
                assert!(rect.left() >= 0. && rect.right() <= width);
                let pos = rect.center();
                for pressed in [true, false] {
                    draw(vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        },
                    ]);
                }
                draw(vec![])
            };
            assert_eq!(click("qa_graphite"), (true, false, SKY));
            assert_eq!(bg_color(), rgb(0x121212));
            assert_eq!(feed::incoming(), rgb(0x272728));
            assert_eq!(feed::outgoing(), rgb(0x1f4359));
            assert_eq!(click("qa_graphite_teal"), (true, false, 2));
            assert_eq!(click("qa_light"), (false, true, 2));
            assert_eq!(click("qa_dark"), (false, false, 2));
            assert_eq!(click("qa_graphite"), (true, false, 2));
            let saved = serde_json::to_vec(&cfg).unwrap();
            let restored = services::Services::new(serde_json::from_slice(&saved).unwrap(), true);
            assert!(restored.cfg.graphite);
            assert_eq!(restored.cfg.graphite_tone, 2);
            replace(None);
        }
    }
}
