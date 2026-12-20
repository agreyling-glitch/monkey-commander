//! Keep the selected game and launch controls in view while browsing details.
use super::*;

impl Library {
    pub(super) fn use_saved_cover(
        &mut self,
        owner: usize,
        image: image::RgbImage,
    ) -> Result<(), String> {
        use sha2::{Digest, Sha256};
        let library = self.path.as_deref().ok_or("Game Library is unavailable")?;
        let dir = library
            .parent()
            .ok_or("Missing library folder")?
            .join("Saved game covers");
        let title = self
            .index
            .titles
            .get(owner)
            .ok_or("Game no longer in library")?;
        let mut png = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        let bytes = png.into_inner();
        let file = dir.join(format!("{:x}.png", Sha256::digest(&bytes)));
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        if !file.exists() || read(&file, bytes.len())? != bytes {
            monkey_commander_infra::write_settings_file(&file, &bytes)
                .map_err(|e| e.to_string())?;
        }

        let old = title
            .members
            .iter()
            .map(|&i| (i, self.db.games[i].art.clone()))
            .collect::<Vec<_>>();
        let downloaded = self.db.prefer_downloaded.contains(&title.key);
        self.db.set_local_cover(title, Some(file.clone()));
        if let Err(e) = self.db.save(library) {
            for (i, art) in old {
                self.db.games[i].art = art;
            }
            if downloaded {
                self.db.prefer_downloaded.insert(title.key.clone());
            }
            return Err(e);
        }
        self.covers.remove(&file);
        self.index.titles[owner].art = Some(file);
        self.metadata.show_cover();
        Ok(())
    }

    pub(super) fn cover_button(&mut self, ui: &mut Ui, dirty: &mut bool) {
        let title = self.index.title(self.selected);
        if ui
            .button("Choose custom cover…")
            .on_hover_text("Choose a local cover for this game")
            .clicked()
            && let Some(path) = pick::game_cover()
        {
            self.covers.remove(&path);
            self.metadata.show_cover();
            self.db.set_local_cover(title, Some(path));
            *dirty = true;
        }
        if title.art.is_some()
            && ui
                .button("Restore cover")
                .on_hover_text("Use downloaded artwork for all versions. The local file is kept.")
                .clicked()
        {
            self.db.restore_cover(title);
            self.metadata.show_cover();
            self.status = format!("{} · Local cover removed", title.name);
            *dirty = true;
        }
    }

    pub(super) fn inspector(
        &mut self,
        ui: &mut Ui,
        height: f32,
        target: Option<&UltimateTarget>,
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        egui::Frame::new()
            .fill(NAV_BG())
            .stroke(Stroke::new(1., theme::BORDER()))
            .corner_radius(8.)
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height((height - 22.).max(100.));
                self.game_header(ui, target, dirty, cmd);
                ui.add_space(2.);
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding.x = 4.;
                    ui.spacing_mut().item_spacing.x = 3.;
                    for (tab, label) in ["Overview", "Versions", "Music", "Config"]
                        .iter()
                        .enumerate()
                    {
                        if ui.selectable_value(&mut self.tab, tab, *label).clicked()
                            && matches!(tab, 1 | 2)
                            && let Some(&j) = self
                                .index
                                .title(self.selected)
                                .members
                                .iter()
                                .find(|&&j| self.db.games[j].music() == (tab == 2))
                        {
                            self.selected = j;
                            self.disk = 0;
                        }
                    }
                });
                ui.separator();
                let id = self.index.title(self.selected).key.clone();
                let available = ui.available_height();
                egui::ScrollArea::vertical()
                    .id_salt(("inspector", &id, self.tab))
                    .max_height(available)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 9.).max(100.));
                        ui.spacing_mut().button_padding.x = 9.;
                        let overview = self.tab == 0;
                        let compact = available < 320.;
                        if overview && !compact {
                            self.inspector_art(
                                ui,
                                (available - 285.).clamp(164., 258.),
                                Some(dirty),
                            );
                            ui.separator();
                        }
                        self.version_picker(ui, dirty);
                        ui.separator();
                        if overview && compact {
                            ui.horizontal(|ui| {
                                self.cover_button(ui, dirty);
                                if self.index.title(self.selected).art.is_none() {
                                    ui.small("F3 to enlarge");
                                }
                            });
                        }
                        let count = self.db.games.len();
                        self.profile_controls(ui, target, dirty, cmd);
                        if !overview || self.db.games.len() != count {
                            return;
                        }
                        if compact {
                            ui.separator();
                            self.inspector_art(ui, 164., None);
                        }
                        ui.separator();
                        ui.strong("Game details");
                        if self.metadata.details(&id).is_none() {
                            ui.weak("Use Details to add game information.");
                        }
                        self.inspector_credits(ui);
                        ui.separator();
                        let game = &self.db.games[self.selected];
                        let title = self.index.title(self.selected);
                        ui.strong("Location");
                        let path = game.files[self.disk].display().to_string();
                        ui.add(egui::Label::new(&path).truncate())
                            .on_hover_text(&path);
                        ui.small(format!(
                            "{}  ·  {}  ·  {} launches",
                            FILTERS[game.source()],
                            game.format(),
                            title.plays
                        ));
                        if let Some((r, _)) = &game.release {
                            ui.small(format!(
                                "{}  {}",
                                r.group.as_deref().unwrap_or_default(),
                                r.year.map(|v| v.to_string()).unwrap_or_default()
                            ));
                        }
                    });
            });
    }

    fn inspector_art(&mut self, ui: &mut Ui, height: f32, cover_action: Option<&mut bool>) {
        ui.horizontal(|ui| {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width() - 210., height), Sense::click());
            ui.painter().rect_filled(rect, 6., theme::BLUE_SOFT());
            self.cover(ui, self.selected, rect.shrink(4.), true);
            if response
                .on_hover_text("Double-click or press F3 to enlarge artwork")
                .double_clicked()
            {
                let id = &self.index.title(self.selected).key;
                self.viewer.open(id, self.metadata.viewing(id));
            }
            ui.allocate_ui_with_layout(
                vec2(198., height),
                Layout::top_down_justified(Align::Min),
                |ui| {
                    ui.set_width(198.);
                    let extra = if cover_action.is_some()
                        && self.index.title(self.selected).art.is_some()
                    {
                        34.
                    } else {
                        0.
                    };
                    ui.add_space(((height - 164. - extra) / 2.).max(0.));
                    self.metadata_line(ui);
                    if let Some(dirty) = cover_action {
                        self.cover_button(ui, dirty);
                    }
                },
            );
        });
    }
}
