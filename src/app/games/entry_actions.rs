//! Review changes to one title before committing a backed-up catalogue edit.
//! An entry is a single location or an ordered set of disks, never a file to delete.
use super::*;
use sources::backup;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Actions {
    review: Option<Review>,
    undo: Option<Undo>,
}

impl Actions {
    pub(super) fn busy(&self) -> bool {
        self.review.is_some()
    }
}

struct Review {
    name: String,
    // Capture the selected version first. A later change to the active filter,
    // selected game or sort order must never redirect the action.
    entries: Vec<(usize, Game)>,
    replacement: Option<Vec<String>>,
    all: bool,
    error: String,
}

struct Undo {
    entries: Vec<(usize, Game)>,
    removed: bool,
    // Ignore short-lived hashes and changes to the library view, but never
    // apply old indices on top of a later edit, import or launch.
    after: Vec<u8>,
    expires: f64,
}

fn encoded<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|e| e.to_string())
}

fn relink(db: &Collection, id: usize, inputs: &[String]) -> Result<Vec<PathBuf>, String> {
    let original = &db.games[id];
    if original.source() != 4 || inputs.len() != original.files.len() {
        return Err("Choose a local entry and keep the same number of disks.".into());
    }
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    for (text, old) in inputs.iter().zip(&original.files) {
        let path = PathBuf::from(text.trim().trim_matches('"'));
        if !path.is_absolute()
            || is_remote(&path)
            || MediaAction::for_path(&path).is_none()
            || ext(&path) != ext(old)
        {
            return Err(format!(
                "Choose a local {} file for {}.",
                ext(old),
                old.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        if !seen.insert(sources::folder_key(&path)) {
            return Err("Each disk must have a different file.".into());
        }
        paths.push(path);
    }
    if paths
        .iter()
        .zip(&original.files)
        .all(|(a, b)| sources::folder_key(a) == sources::folder_key(b))
    {
        return Err("Choose a different file or folder.".into());
    }
    let mut candidate = original.clone();
    candidate.files.clone_from(&paths);
    let report = sources::missing::find(
        std::slice::from_ref(&candidate),
        &sources::Progress::default(),
    )?;
    if report.skipped > 0
        || !report.unavailable.is_empty()
        || !report.missing.is_empty()
        || !report.incomplete.is_empty()
    {
        return Err("Check every file. Use existing files in accessible local folders.".into());
    }
    if let Some((_, other)) = db.games.iter().enumerate().find(|(i, g)| {
        *i != id
            && g.release.is_none()
            && g.files
                .iter()
                .any(|p| seen.contains(&sources::folder_key(p)))
    }) {
        return Err(format!(
            "A file already belongs to “{}”. Choose a different copy.",
            other.title
        ));
    }
    Ok(paths)
}

impl Review {
    fn chosen(&self) -> &[(usize, Game)] {
        if self.all && self.replacement.is_none() {
            &self.entries
        } else {
            &self.entries[..1]
        }
    }

    fn change(&self, lib: &Library) -> Result<Collection, String> {
        let source = &lib.db;
        let changed = "The title changed. Close this window and select the game again.";
        for (i, game) in self.chosen() {
            if encoded(source.games.get(*i).ok_or(changed)?)? != encoded(game)? {
                return Err(changed.into());
            }
        }
        let id = self.entries[0].0;
        if self.all && lib.index.title(id).members.len() != self.entries.len() {
            return Err(changed.into());
        }
        let mut next = source.clone();
        if let Some(inputs) = &self.replacement {
            let game = &mut next.games[id];
            game.files = relink(source, id, inputs)?;
            game.digest = None;
        } else {
            let ids: HashSet<_> = self.chosen().iter().map(|(i, _)| *i).collect();
            let mut row = 0;
            next.games.retain(|_| {
                let keep = !ids.contains(&row);
                row += 1;
                keep
            });
        }
        Ok(next)
    }

    fn draw(&mut self, ui: &mut Ui) -> (bool, bool) {
        let bounds = ui.ctx().content_rect();
        ui.set_width((bounds.width() - 72.).clamp(300., 558.));
        let locating = self.replacement.is_some();
        ui.heading(if locating {
            "Locate replacement"
        } else {
            "Remove from library?"
        });
        ui.add(egui::Label::new(RichText::new(&self.name).strong()).truncate())
            .on_hover_text(&self.name);
        if locating {
            ui.label(
                "Choose the same edition and format. Keep disk sides in their original order.",
            );
        } else if self.entries.len() > 1 {
            let n = self.entries.len();
            let music = self.entries.iter().filter(|(_, g)| g.music()).count();
            let note = match music {
                0 => String::new(),
                1 => ", including 1 soundtrack".into(),
                _ => format!(", including {music} soundtracks"),
            };
            ui.checkbox(
                &mut self.all,
                format!("Remove all versions and copies ({n} entries{note})"),
            );
            if !self.all {
                ui.small("Only the location or disk set below will be removed.");
            }
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(("entry-paths", self.entries[0].0, locating, self.all))
            .max_height((bounds.height() - 300.).clamp(96., 280.))
            .show(ui, |ui| {
                if let Some(inputs) = &mut self.replacement {
                    for (side, (old, input)) in
                        self.entries[0].1.files.iter().zip(inputs).enumerate()
                    {
                        ui.push_id(side, |ui| {
                            let title = if self.entries[0].1.files.len() > 1 {
                                format!("Disk {}", side + 1)
                            } else {
                                "Current file".into()
                            };
                            ui.strong(title);
                            ui.add(egui::Label::new(old.display().to_string()).wrap());
                            ui.horizontal(|ui| {
                                let width = (ui.available_width() - 116.).max(140.);
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(input)
                                            .desired_width(width)
                                            .hint_text("Paste a file path or browse…"),
                                    )
                                    .changed()
                                {
                                    self.error.clear();
                                }
                                if ui.button("Browse…").clicked()
                                    && let Some(p) = pick::game_file(old.parent())
                                {
                                    *input = p.display().to_string();
                                    self.error.clear();
                                }
                            });
                        });
                    }
                } else {
                    for (row, (_, game)) in self.chosen().iter().enumerate() {
                        if row > 0 {
                            ui.separator();
                        }
                        ui.strong(format!("{}  ·  {}", FILTERS[game.source()], game.format()));
                        ui.add(egui::Label::new(game.location()).wrap().selectable(true));
                        for side in game.files.iter().skip(1) {
                            ui.add(
                                egui::Label::new(side.display().to_string())
                                    .wrap()
                                    .selectable(true),
                            );
                        }
                    }
                }
            });
        ui.separator();
        if locating {
            ui.label("The entry keeps its title, favourite, history, profile and artwork links.");
            ui.colored_label(
                YELLOW,
                "Saves tied to the original path or file contents may no longer match.",
            );
        } else {
            ui.label("The listed entries and their play history will be removed. Game files and saves stay on disk.");
            ui.colored_label(YELLOW, "Saved games may become unlinked.");
        }
        ui.small("The library will be backed up before this change.");
        if !self.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.error).color(YELLOW)).truncate())
                .on_hover_text(&self.error);
        }
        ui.horizontal(|ui| {
            let cancel = ui.button("Cancel").clicked();
            let label = if locating {
                "Update location"
            } else if self.all {
                "Remove all versions"
            } else {
                "Remove from library"
            };
            let color = if locating { BLUE() } else { RED };
            let confirm = ui
                .add(
                    egui::Button::new(RichText::new(label).strong().color(on_accent(color)))
                        .fill(color),
                )
                .clicked();
            (cancel, confirm)
        })
        .inner
    }
}

impl Library {
    pub(super) fn request_remove(&mut self, i: usize) {
        self.review_entry(i, false);
    }

    pub(super) fn locate_replacement(&mut self, i: usize) {
        self.review_entry(i, true);
    }

    fn review_entry(&mut self, i: usize, locate: bool) {
        if self.entry_actions.busy()
            || self.job.is_some()
            || self.states.busy()
            || self.source_manager.is_some()
        {
            return;
        }
        let Some(game) = self.db.games.get(i) else {
            return;
        };
        if locate && game.source() != 4 {
            self.status = "Choose a local copy to update its location.".into();
            return;
        }
        let title = self.index.title(i);
        let mut entries = vec![(i, game.clone())];
        if !locate {
            entries.extend(
                title
                    .members
                    .iter()
                    .copied()
                    .filter(|&j| j != i)
                    .map(|j| (j, self.db.games[j].clone())),
            );
        }
        self.entry_actions.review = Some(Review {
            name: title.name.clone(),
            entries,
            replacement: locate
                .then(|| game.files.iter().map(|p| p.display().to_string()).collect()),
            all: false,
            error: String::new(),
        });
    }

    fn commit_entry(&mut self, next: Collection, focus: usize) -> Result<(), String> {
        if self.job.is_some() || self.states.busy() || self.source_manager.is_some() {
            return Err("Wait for the current library operation to finish.".into());
        }
        let path = self.path.as_deref().ok_or("Library is unavailable.")?;
        backup::apply(path, &self.db, &next)?;
        self.db = next;
        self.selected = focus.min(self.db.games.len().saturating_sub(1));
        self.disk = 0;
        self.tab = 0;
        self.reselect = false;
        self.states.select(None);
        self.rebuild();
        self.detect_copies();
        Ok(())
    }

    fn apply_review(&mut self, review: &Review, now: f64) -> Result<(), String> {
        let next = review.change(self)?;
        let removed = review.replacement.is_none();
        let mut focus = review.entries[0].0;
        if removed
            && !review.all
            && let Some((other, _)) = review.entries.get(1)
        {
            focus = *other - usize::from(*other > focus);
        }
        let after = encoded(&next.games)?;
        self.commit_entry(next, focus)?;
        self.status = if removed {
            format!("{} · Removed from library", review.name)
        } else {
            format!("{} · Updated location", review.name)
        };
        self.entry_actions.undo = Some(Undo {
            entries: review.chosen().to_vec(),
            removed,
            after,
            expires: now + 12.,
        });
        Ok(())
    }

    fn undo_entry(&mut self, mut undo: Undo) -> Result<(), String> {
        if encoded(&self.db.games)? != undo.after {
            return Err(
                "Library changed. Review your earlier catalogue under Library Sources → Backups."
                    .into(),
            );
        }
        let focus = undo.entries[0].0;
        let mut next = self.db.clone();
        if undo.removed {
            undo.entries.sort_unstable_by_key(|(i, _)| *i);
            for (i, entry) in undo.entries {
                next.games.insert(i, entry);
            }
        } else {
            next.games[focus] = undo.entries.remove(0).1;
        }
        self.commit_entry(next, focus)?;
        self.status = "Library change undone.".into();
        Ok(())
    }

    pub(super) fn show_entry_actions(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(mut review) = self.entry_actions.review.take() {
            let modal =
                egui::Modal::new(Id::unique("entry-change")).show(ctx, |ui| review.draw(ui));
            let (cancel, confirm) = modal.inner;
            if confirm {
                if let Err(e) = self.apply_review(&review, now) {
                    review.error = e;
                    self.entry_actions.review = Some(review);
                }
                ctx.request_repaint();
            } else if !cancel && !modal.should_close() {
                self.entry_actions.review = Some(review);
            }
            return;
        }
        let Some(undo) = &self.entry_actions.undo else {
            return;
        };
        if now >= undo.expires {
            self.entry_actions.undo = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(undo.expires - now));
        if self.source_manager.is_some() || egui::Popup::is_any_open(ctx) {
            return;
        }
        let mut apply = false;
        let mut dismiss = false;
        egui::Area::new(Id::unique("entry-undo"))
            .order(egui::Order::Middle)
            .movable(false)
            .anchor(Align2::CENTER_BOTTOM, vec2(0., -46.))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(CARD())
                    .corner_radius(9.)
                    .stroke(Stroke::new(1., theme::BORDER()))
                    .inner_margin(10)
                    .shadow(ctx.global_style().visuals.popup_shadow)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong(if undo.removed {
                                "Removed from library"
                            } else {
                                "Location updated"
                            });
                            apply = ui
                                .add_enabled(
                                    self.job.is_none() && !self.states.busy(),
                                    egui::Button::new("Undo"),
                                )
                                .clicked();
                            dismiss = icon_btn(ui, Glyph::Close, TEXT_SOFT(), "Dismiss").clicked();
                        });
                    });
            });
        if apply || dismiss {
            let undo = self.entry_actions.undo.take().unwrap();
            if apply && let Err(e) = self.undo_entry(undo) {
                self.status = e;
            }
        }
    }
}
