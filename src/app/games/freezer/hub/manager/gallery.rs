//! Title-wide save previews on the library shelf.
use super::*;

fn layout(width: f32, count: usize) -> (usize, f32) {
    let columns = if width >= 542. {
        4
    } else if width >= 375. {
        3
    } else {
        2
    };
    let size = ((width + 10.) / columns as f32 - 10.).clamp(84., 128.);
    (columns.min(count), size)
}

impl Browser {
    pub(in crate::app::games) fn alternative(
        &self,
        games: &[Game],
        members: &[usize],
        selected: usize,
    ) -> Option<usize> {
        members
            .iter()
            .copied()
            .filter(|&j| {
                let g = &games[j];
                j != selected
                    && g.release.is_none()
                    && g.files.len() == 1
                    && !g.music()
                    && self
                        .hub
                        .cat
                        .files
                        .get(&g.files[0])
                        .is_some_and(|info| info.eligible)
            })
            .min_by_key(|&j| {
                let g = &games[j];
                let info = &self.hub.cat.files[&g.files[0]];
                (
                    !self.hub.cat.by_version.contains_key(&j),
                    !g.preferred,
                    !matches!(info.status, "Hardware verified" | "VICE verified"),
                    j,
                )
            })
    }

    pub(in crate::app::games) fn enable(
        &self,
        path: &Path,
        overrides: &mut HashMap<String, Mode>,
    ) -> bool {
        let Some(info) = self.hub.cat.files.get(path).filter(|i| i.eligible) else {
            return false;
        };
        overrides.remove(&info.id).is_some()
    }

    pub(in crate::app::games) fn compatibility(&self, ui: &mut Ui, path: &Path, supported: bool) {
        if supported && let Some(info) = self.hub.cat.files.get(path) {
            ui.colored_label(info.colour(), RichText::new(info.status).small())
                .on_hover_text(
                    "Monkey Freeze compatibility for this version. Results can vary by game state.",
                );
        } else if self.indexing(path) {
            ui.small("Checking this version…");
        } else {
            ui.weak(RichText::new("Monkey Freeze requires a compatible local PRG.").small());
        }
    }

    pub(in crate::app::games) fn can_resume(&self, i: usize, frozen: bool) -> bool {
        self.latest(i, frozen).is_some()
    }

    pub(in crate::app::games) fn continue_button(
        &self,
        ui: &mut Ui,
        i: usize,
        target: Option<&UltimateTarget>,
        states: &mut States,
        cmd: &mut Option<Command>,
        frozen: bool,
    ) {
        let Some(row) = self.latest(i, frozen) else { return };
        let hint = "Connect an Ultimate and finish any current transfer.";
        let button = if egui::containers::menu::is_in_menu(ui) {
            let response = menubar::context_item_sized(
                ui, Glyph::FastForward, "Continue", "", target.is_some(), false, ui.spacing().interact_size.y,
            );
            if target.is_none() {
                response.on_hover_text(hint);
                return;
            }
            response
        } else {
            ui.add_enabled(
                target.is_some(),
                egui::Button::new("Continue").min_size(vec2(100., 38.)),
            ).on_disabled_hover_text(hint)
        };
        if button.on_hover_text(format!("Review latest playable save · {}", self.caption(row))).clicked()
            && let Some(t) = target
        {
            self.load(row, t, states, cmd);
        }
    }

    fn last_loaded(&self, rows: &[Entry]) -> Option<Entry> {
        rows.iter()
            .filter_map(|&row| {
                let Entry::Monkey(k) = row else { return None };
                let c = &self.cards[k];
                let (pos, event) = c.history.iter().enumerate().rev().find(|(_, e)| {
                    matches!(
                        e.kind.as_str(),
                        "Cold start" | "Memory verified" | "Loaded file"
                    )
                })?;
                if event.kind == "Loaded file" {
                    if c.save.path.file_name()?.to_str()? != event.text {
                        return None;
                    }
                } else if c.save.slot != event.slot {
                    return None;
                }
                Some(((&event.time, pos), row))
            })
            .max_by_key(|(key, _)| *key)
            .map(|(_, row)| row)
    }

    pub(in crate::app::games) fn gallery(
        &mut self,
        ui: &mut Ui,
        i: usize,
        target: Option<&UltimateTarget>,
        states: &mut States,
        cmd: &mut Option<Command>,
    ) {
        let width = ui.available_width();
        let rows = self.hub.cat.saves(i).to_vec();
        let (count, w) = layout(width, rows.len());
        ui.spacing_mut().item_spacing.y = 3.;
        ui.horizontal(|ui| {
            ui.strong("Saved Games");
            if !rows.is_empty() {
                ui.weak(format!("({})", rows.len()));
            }
            if self.checking_saves() {
                ui.spinner();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(RichText::new("View all").color(BLUE())).frame(false))
                    .on_hover_text("Browse saves and history for all versions")
                    .clicked()
                {
                    self.version(i);
                }
            });
        });
        if rows.is_empty() {
            ui.add_space(12.);
            ui.weak(if self.checking_saves() {
                "Checking saved games…"
            } else {
                "No saves for this game yet."
            });
            return;
        }
        let loaded = self.last_loaded(&rows);
        let show = if ui.ctx().content_rect().width() < 776. {
            rows.len()
        } else {
            count
        };
        egui::ScrollArea::horizontal()
            .id_salt(("gallery", i))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    for &row in rows.iter().take(show) {
                        let title = self.caption(row);
                        let date = grid::when(self.time(row));
                        ui.allocate_ui_with_layout(
                            vec2(w, 0.),
                            Layout::top_down(Align::Center),
                            |ui| {
                                ui.set_width(w);
                                let active = Some(row) == loaded;
                                match row {
                                    Entry::Monkey(k) => {
                                        let response = thumbnail_response(
                                            ui,
                                            &mut self.cards[k],
                                            w,
                                        )
                                        .on_hover_text(
                                            "Click to enlarge · Right-click for save actions",
                                        );
                                        if active || response.hovered() {
                                            ui.painter().rect_stroke(
                                                response.rect,
                                                3.,
                                                Stroke::new(2., if active { TEAL } else { BLUE() }),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                        if response.clicked() {
                                            self.perform_preview(ui, k);
                                        }
                                        response.context_menu(|ui| {
                                            let save = self.cards[k].save.clone();
                                            if ui
                                                .add_enabled(
                                                    target.is_some() && self.can_continue(k),
                                                    egui::Button::new("Load…"),
                                                )
                                                .clicked()
                                                && let Some(t) = target
                                            {
                                                self.load(row, t, states, cmd);
                                                ui.close();
                                            }
                                            if ui.button("Rename…").clicked() {
                                                self.hub.rename = Some((
                                                    save.clone(),
                                                    self.cards[k].name.clone(),
                                                ));
                                                ui.close();
                                            }
                                            if ui.button("Use as cover").clicked() {
                                                self.version(i);
                                                self.perform_preview(ui, k);
                                                if self.hub.preview_file.as_ref()
                                                    == Some(&save.path)
                                                    && let Some(&owner) =
                                                        self.hub.cat.owners.get(&row)
                                                    && let Some(image) =
                                                        self.hub.preview_pixels.take()
                                                {
                                                    *cmd = Some(Command::Cover(owner, image));
                                                    self.hub.preview = None;
                                                    self.hub.preview_file = None;
                                                    self.dismiss();
                                                }
                                                ui.close();
                                            }
                                            if ui.button("Save history…").clicked() {
                                                self.version(i);
                                                self.hub.tab = Tab::History;
                                                ui.close();
                                            }
                                            ui.separator();
                                            if ui.button("Delete…").clicked() {
                                                self.perform(ui, Intent::Delete(save));
                                                ui.close();
                                            }
                                        });
                                    }
                                    Entry::Checkpoint(k) => {
                                        let slot = &self.hub.cat.legacy[k].slot;
                                        if states.preview_sized(ui, slot, vec2(w, w * 0.75)) {
                                            let path = slot.dir.clone();
                                            self.preview_checkpoint(states, path);
                                        }
                                    }
                                }
                                ui.add(
                                    egui::Label::new(RichText::new(&title).small().color(
                                        if active {
                                            TEAL
                                        } else {
                                            ui.visuals().text_color()
                                        },
                                    ))
                                    .truncate(),
                                )
                                .on_hover_text(&title);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&date).size(11.).color(TEXT_SOFT()),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(if active {
                                    format!("Last loaded · {date}")
                                } else {
                                    date
                                });
                            },
                        );
                    }
                });
            });
    }

    pub(super) fn rename_dialog(&mut self, ui: &mut Ui) {
        let Some((save, name)) = &mut self.hub.rename else {
            return;
        };
        let mut apply = false;
        let modal = egui::Modal::new(Id::unique("gallery-rename")).show(ui.ctx(), |ui| {
            ui.heading(format!("Rename Slot {}", save.slot));
            ui.add(
                egui::TextEdit::singleline(name)
                    .char_limit(40)
                    .hint_text("Slot name"),
            );
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel").clicked();
                apply = ui.button("Rename").clicked();
                cancel
            })
            .inner
        });
        if apply {
            let result = record(save.path.parent().unwrap(), save.slot, "Name", name.trim());
            if result.is_ok() {
                for c in &mut self.cards {
                    if c.save.game.id == save.game.id && c.save.slot == save.slot {
                        c.name = name.trim().to_owned();
                    }
                }
            }
            self.outcome(result);
            if !self.error.is_empty() {
                self.all();
            }
        }
        if apply || modal.inner || modal.should_close() {
            self.hub.rename = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_sizes_fit_each_column_count() {
        for width in 300..=1600 {
            let (n, w) = layout(width as f32, 9);
            assert!((2..=4).contains(&n));
            assert!(w * n as f32 + 10. * (n - 1) as f32 <= width as f32 + 0.01);
        }
        assert_eq!(layout(800., 8), (4, 128.));
    }
}
