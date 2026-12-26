//! Shared layout for library dialogs and management windows.
use super::*;

pub(super) fn title_header(
    ui: &mut Ui,
    lib: &mut Library,
    caption: &str,
    subtitle: &str,
    tooltip: &str,
) -> bool {
    let i = lib.selected;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 15.;
        let (art, _) = ui.allocate_exact_size(vec2(68., 82.), Sense::hover());
        lib.cover(ui, i, art, false);
        let t = lib.index.title(i);
        let width = ui.available_width() - 44.;
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 3.;
            ui.label(RichText::new(caption).font(semibold(14.)).color(BLUE()));
            ui.add(egui::Label::new(RichText::new(&t.name).font(semibold(24.))).truncate())
                .on_hover_text(&t.name);
            let detail = RichText::new(subtitle).font(regular(13.)).color(TEXT_SOFT());
            ui.add(egui::Label::new(detail).truncate()).on_hover_text(tooltip);
        });
        icon_btn(ui, Glyph::Close, TEXT_SOFT(), "Close").clicked()
    })
    .inner
}

pub(super) fn primary(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(semibold(14.))
                .color(on_accent(BLUE())),
        )
        .fill(BLUE())
        .min_size(vec2(94., 34.)),
    )
    .clicked()
}

pub(super) fn surface() -> egui::Frame {
    egui::Frame::new()
        .fill(NAV_BG())
        .corner_radius(9.)
        .stroke(Stroke::new(1., BORDER()))
}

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
    surface().inner_margin(12)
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
    pub(super) fn settings_panel(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>) -> Option<Command> {
        if !self.settings_open {
            return None;
        }
        let mut command = None;
        let mut changed = false;
        let mut shelf_changed = false;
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
                shelf_changed = self.db.shelf.settings(ui);
                ui.collapsing("Monkey Freeze",|ui|{
                    let prefs=&mut self.db.freeze_options;
                    if ui.checkbox(&mut prefs.remember,"Remember launch preference per game version").changed(){
                        self.session_modes.clear();
                        changed=true;
                    }
                    changed |= ui.checkbox(&mut prefs.resume_save,"Automatically resume after saving").changed();
                    changed |= ui.checkbox(&mut prefs.resume_load,"Automatically resume after a live restore").changed();

                    changed |= ui.checkbox(&mut prefs.confirm_reset,"Confirm before resetting the C64").changed();
                    if !prefs.confirm_reset {ui.colored_label(YELLOW,"Play, Continue, Load and Quick load can reset the C64 immediately and discard unsaved progress. Only open trusted saves.");}
                    changed |= ui.checkbox(&mut prefs.technical,"Show technical information by default").changed();
                    ui.small("New sessions use these settings. Advanced pause controls always resume manually.");
                });
                ui.collapsing("Advanced settings", |ui| {
                    section(ui,Glyph::Archive,"Monkey Freeze · Save history",|ui|{
                        let prefs=&mut self.db.freeze_options;
                        ui.horizontal_wrapped(|ui|{
                            ui.label("Previous saves per slot");
                            changed |= ui.add(egui::DragValue::new(&mut prefs.previous_saves).range(0..=20)).changed();
                        });
                        changed |= ui.checkbox(&mut prefs.keep_recovery,"Keep live restore backups").changed();
                        ui.small("New sessions trim older versions after a verified save. Quick saves have their own history. Zero keeps only the current save.");
                        ui.small("Live restores always verify a backup first. When enabled, each slot keeps the same number of backups, with a minimum of one.");
                        if ui.button("Review and clear save history…").clicked(){
                            self.settings_open=false;
                            self.freezer.history();
                        }
                    });
                    section(ui, Glyph::Drive, "Action Replay Professional v5", |ui| {
                        ui.small("Optional cartridge for PAL single-load BASIC programs. Open Saved Games → Advanced for launch and capture controls.");
                        self.states.cartridge_controls(ui);
                    });
                });
                section(ui, Glyph::Microchip, "Developer tools", |ui| {
                    changed |= ui.checkbox(&mut self.db.developer_tools, "Enable Developer tools").changed();
                    if !self.db.developer_tools {
                        ui.small("Optional tools for testing Monkey Freeze and troubleshooting games.");
                        return;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(target.is_some(), |ui| {
                            if ui.button("Freeze diagnostics…").clicked() {
                                command = Some(Command::Tool(target.unwrap().clone(), FreezeTool::Diagnostics));
                            }
                            if ui.button("Test cartridges…").clicked() {
                                command = Some(Command::Tool(target.unwrap().clone(), FreezeTool::TestCartridges));
                            }
                        });
                        if ui.button("Compatibility reports…").clicked() {
                            self.freezer.reports();
                            self.settings_open = false;
                        }
                    });
                    if target.is_none() {
                        ui.weak("Connect an Ultimate and finish any pending transfer or pause to use live tools.");
                    }
                    ui.small("For hardware tracking, choose Start tracking in diagnostics or right-click a game’s launch button. Use a trusted network.");
                    ui.small("Test cartridges cover versions 0.2–0.8. Launching one resets the C64.");
                });
            });
        });
        if modal.should_close() || command.is_some() {
            self.settings_open = false;
        }
        if changed {
            self.reselect = true;
            self.save();
        } else if shelf_changed && let Some(path) = &self.path && let Err(e) = self.db.save(path) {
            self.status = format!("Could not save shelf settings · {e}");
        }
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn freeze_preferences_migrate_and_persist(){
        let mut db:Collection=serde_json::from_str(r#"{"games":[],"inspector":false}"#).unwrap();
        let f=&mut db.freeze_options;
        assert!(f.confirm_reset && f.remember && f.resume_save && f.resume_load && f.keep_recovery && !f.technical);
        assert_eq!(f.previous_saves,3);
        f.previous_saves=5;
        f.resume_load=false;
        f.technical=true;
        f.remember=false;
        let saved:Collection=serde_json::from_slice(&serde_json::to_vec(&db).unwrap()).unwrap();
        let f=saved.freeze_options;
        assert_eq!(f.previous_saves,5);
        assert!(f.confirm_reset && !f.remember && f.resume_save && !f.resume_load && f.keep_recovery && f.technical);
    }
    #[test]
    fn freeze_developer_tools_are_opt_in_and_persist() {
        let mut lib = Library::default();
        lib.db = serde_json::from_str(r#"{"games":[],"inspector":false}"#).unwrap();
        assert!(!lib.db.developer_tools);
        lib.settings_open = true;
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &Default::default());
        for enabled in [false, true, false] {
            lib.db.developer_tools = enabled;
            lib.db = serde_json::from_slice(&serde_json::to_vec(&lib.db).unwrap()).unwrap();
            let mut labels = HashSet::new();
            for _ in 0..4 {
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1100., 940.))),
                    ..Default::default()
                }, |ui| { lib.settings_panel(ui, None); });
                out.textures_delta.clear();
                labels.clear();
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        labels.insert(t.galley.job.text.clone());
                    }
                }
            }
            assert!(labels.contains("Enable Developer tools"));
            for label in ["Freeze diagnostics…", "Test cartridges…", "Compatibility reports…"] {
                assert_eq!(labels.contains(label), enabled, "{label}");
            }
        }
    }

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
                    |ui| { lib.settings_panel(ui, None); },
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
                "Advanced settings",
            ] {
                assert!(
                    labels.contains(label),
                    "{size:?} missing {label} {labels:?}"
                );
            }
        }
    }
}
