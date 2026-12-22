use eframe::egui;
fn main() {
    let ctx = egui::Context::default();
    let mut max_count = 0;
    let start = std::time::Instant::now();
    for i in 0..120 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 720.),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut buf = String::from("Проверка\nввода ✅");
                ui.text_edit_multiline(&mut buf);
                egui::ScrollArea::vertical()
                    .vertical_scroll_offset(i as f32 * 250.)
                    .show_rows(ui, 54., 50_000, |ui, range| {
                        max_count = range.len().max(max_count);
                        for row in range {
                            ui.add(
                                egui::Label::new(format!("Сообщение {row}, hello"))
                                    .selectable(true),
                            );
                        }
                    });
            });
        });
    }
    println!("120 frames, max rows {max_count}, {:?}", start.elapsed());
}
