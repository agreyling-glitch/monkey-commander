use super::*;

impl LiveScreen {
    pub(super) fn show_exports(&self, ui: &mut Ui) {
        if self.finishing.is_none() && self.replay.worker.is_none() {
            return;
        }
        egui::Panel::bottom("ultimate-live-exports")
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(CARD())
                    .inner_margin(Margin::symmetric(12, 7)),
            )
            .show(ui, |ui| {
                if let Some((path, recording)) = &self.finishing {
                    row(
                        ui,
                        tr!("Сохранение записи", "Saving recording"),
                        path,
                        recording.progress(),
                        false,
                    );
                }
                if self.replay.worker.is_some() {
                    self.replay.show_progress(ui);
                }
            });
    }
}

pub(super) fn row(
    ui: &mut Ui,
    title: &str,
    path: &std::path::Path,
    percent: Option<u8>,
    cancellable: bool,
) -> bool {
    let mut cancel = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        if ui.available_width() > 340. {
            let (icon, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
            icons::glyph(ui.painter(), icon, Glyph::Video, BLUE());
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if cancellable {
                cancel = ui.button(tr!("Отмена", "Cancel")).clicked();
            }
            if let Some(value) = percent {
                ui.label(
                    egui::RichText::new(format!("{value}%"))
                        .font(semibold(14.))
                        .color(BLUE()),
                );
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(title).font(semibold(13.)).color(TEXT()))
                        .truncate(),
                );
                if ui.available_width() > 100. {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(name.as_ref())
                                .font(regular(12.))
                                .color(TEXT_SOFT()),
                        )
                        .truncate(),
                    );
                }
            })
            .response
            .on_hover_text(path.display().to_string());
        });
    });
    let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(track, 4, BORDER());
    let fill = match percent {
        Some(value) => {
            track.with_max_x(track.left() + track.width() * f32::from(value.min(100)) / 100.)
        }
        None => {
            // Native recordings can finish without reporting frame counts.
            ui.ctx().request_repaint_after(Duration::from_millis(33));
            let phase = ui.input(|i| (i.time * 3.).cos() as f32);
            let left = track.left() + track.width() * 0.38 * (1. - phase);
            egui::Rect::from_min_size(
                egui::pos2(left, track.top()),
                vec2(track.width() * 0.24, track.height()),
            )
        }
    };
    if fill.width() > 0. {
        painter.rect_filled(fill, 4, BLUE());
    }
    cancel
}
