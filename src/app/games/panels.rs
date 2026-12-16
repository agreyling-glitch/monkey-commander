//! Common layout for the library's two management windows.
use super::*;

pub(super) fn header(ui: &mut Ui, icon: Glyph, title: &str, subtitle: &str) -> bool {
    // The default egui area height is smaller than either panel on a desktop.
    ui.set_max_height((ui.ctx().content_rect().height() - 52.).max(240.));
    let mut close = false;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(42., 42.), Sense::hover());
        ui.painter().rect_filled(rect, 10., BLUE_SOFT());
        icons::glyph(ui.painter(), rect.shrink(10.), icon, BLUE());
        let width = ui.available_width() - 45.;
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(RichText::new(title).font(semibold(19.)));
            ui.add(egui::Label::new(RichText::new(subtitle).small().color(TEXT_SOFT())).truncate())
                .on_hover_text(subtitle);
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close = icon_btn(ui, Glyph::Close, TEXT_SOFT(), "Close").clicked();
        });
    });
    ui.add_space(5.);
    ui.separator();
    close
}

pub(super) fn section(ui: &mut Ui, icon: Glyph, title: &str, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(NAV_BG())
        .stroke(Stroke::new(1., theme::BORDER()))
        .corner_radius(9.)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.;
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(17., 17.), Sense::hover());
                icons::glyph(ui.painter(), rect, icon, BLUE());
                ui.label(RichText::new(title).font(semibold(15.)));
            });
            body(ui);
        });
}

impl Library {
    pub(super) fn settings_panel(&mut self, ui: &mut Ui) {
        if !self.settings_open {
            return;
        }
        let mut changed = false;
        let modal = egui::Modal::new(Id::unique("library-settings")).show(ui.ctx(), |ui| {
            let bounds = ui.ctx().content_rect();
            ui.set_width((bounds.width()-64.).clamp(300., 610.));
            ui.spacing_mut().item_spacing.y = 9.;
            if header(ui, Glyph::Gear, "Library settings", "Changes are saved automatically on this PC.") {
                self.settings_open = false;
            }
            egui::ScrollArea::vertical().id_salt("library-options").max_height((bounds.height()-132.).max(150.)).show(ui, |ui| {
                section(ui, Glyph::Game, "Format priority", |ui| {
                    ui.small("Choose the first format to try when a game has no preferred version.");
                    ui.horizontal_wrapped(|ui| {
                        for (i, name) in PRIORITIES.iter().enumerate() {
                            changed |= ui.selectable_value(&mut self.db.priority, i, *name).changed();
                        }
                    });
                });
                section(ui, Glyph::Drive, "Save states", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("Action Replay Professional v5");
                        ui.weak("Optional");
                    });
                    ui.small("Use your own CRT to enable Play with Action Replay for single-load PAL BASIC programs.");
                    self.states.cartridge_controls(ui);
                    ui.separator();
                    ui.strong("Without a cartridge");
                    ui.small("You can resume existing backups and use native saves for supported PAL editions of Wizball and Frogger.");
                });
            });
        });
        if modal.should_close() {
            self.settings_open = false;
        }
        if changed {
            self.reselect = true;
            self.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_settings_fit_small_and_desktop_windows() {
        for size in [vec2(740., 540.), vec2(1000., 740.)] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, &Default::default());
            let mut lib = Library::default();
            lib.settings_open = true;
            lib.states.cart =
                Some(format!("{}.crt", "A very long cartridge filename ".repeat(7)).into());
            let mut labels = HashSet::new();
            for _ in 0..4 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                        ..Default::default()
                    },
                    |ui| lib.settings_panel(ui),
                );
                out.textures_delta.clear();
                labels.clear();
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        let rect = Rect::from_min_size(t.pos, t.galley.size());
                        if shape.clip_rect.contains(rect.center())
                            && rect.right() <= size.x
                            && rect.bottom() <= size.y
                        {
                            labels.insert(t.galley.job.text.clone());
                        }
                    }
                }
            }
            for label in [
                "Library settings",
                "Format priority",
                "Save states",
                "Change cartridge…",
                "Without a cartridge",
            ] {
                assert!(
                    labels.contains(label),
                    "{size:?} missing {label} {labels:?}"
                );
            }
        }
    }
}
