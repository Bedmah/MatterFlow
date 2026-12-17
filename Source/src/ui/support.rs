use super::*;
pub(super) fn developer(ui: &mut Ui, l: Lang) -> Response {
    let (r, b) = kit::line(ui, 48.);
    let at = r.left_center();
    settings::telegram(ui, at + vec2(19., 0.));
    truncated(
        ui,
        at + vec2(46., -9.),
        l.t("Разработчик", "Developer"),
        font(15.),
        txt_color(),
        r.width() - 72.,
    );
    truncated(
        ui,
        at + vec2(46., 10.),
        "Telegram · @bebmah",
        font(13.),
        acc_color(),
        r.width() - 60.,
    );
    mark(
        ui,
        r.right_center() - vec2(13., 0.),
        "external-link",
        15.,
        dim_color(),
    );
    if b.clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(settings::SUPPORT_URL));
        ui.close()
    }
    b.on_hover_text(settings::SUPPORT_URL)
}
#[test]
fn telegram_menu_click_only() {
    for width in [220., 310.] {
        let ctx = Context::default();
        let mut pos = Pos2::ZERO;
        for i in 0..3 {
            let events = if i == 0 {
                vec![]
            } else {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: i == 1,
                        modifiers: Modifiers::NONE,
                    },
                ]
            };
            let out = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(width);
                        pos = developer(ui, Lang(false)).rect.center();
                    });
                },
            );
            assert!(out.shapes.iter().any(
                |s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="Telegram · @bebmah")
            ));
            let count = out
                .platform_output
                .commands
                .iter()
                .filter(
                    |cmd| matches!(cmd,OutputCommand::OpenUrl(u) if u.url==settings::SUPPORT_URL),
                )
                .count();
            assert_eq!(count, usize::from(i == 2));
        }
    }
}
