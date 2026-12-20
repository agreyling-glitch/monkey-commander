//! Local dashboard. Only authenticated pauses can consume a prepared action.
use super::*;
use std::path::Path;

pub(super) enum Prepared {
    Save(usize, Option<[u8; 32]>),
    Load(SavedGame),
}
#[derive(Default)]
pub(super) struct Board {
    pub(super) queued: Option<Prepared>,
    pub(super) capture: Option<usize>,
    pub(super) loading: Option<PathBuf>,
    pub(super) rename: Option<(usize, String)>,
    details: Option<usize>,
    selected: usize,
    pub(super) diagnostics: bool,
}

fn stamp(s: &str) -> String {
    let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) else {
        return s.to_string();
    };
    let local = dt.with_timezone(&chrono::Local);
    if local.date_naive() == chrono::Local::now().date_naive() {
        local.format("Today · %H:%M").to_string()
    } else {
        local.format("%d %b %Y · %H:%M").to_string()
    }
}
fn recovery(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|s| s.to_string_lossy().starts_with("Recovery"))
}
fn heading(ui: &mut Ui, label: &str, count: String) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).font(semibold(15.)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.weak(count);
        });
    });
}

impl Panel {
    pub(in super::super) fn diagnostics(&self) -> bool {
        self.board.diagnostics
    }
    pub(in super::super) fn diagnostics_toggle(&mut self) {
        self.settings_open = false;
        self.board.diagnostics = !self.board.diagnostics;
    }
    pub(in super::super) fn settings_button(&mut self, ui: &mut Ui) {
        let color = if self.settings_open { ORANGE } else { TEXT_SOFT() };
        if icon_btn(ui, Glyph::Gear, color, "Monkey Freeze settings").clicked() {
            self.settings_open = !self.settings_open;
            self.board.diagnostics = false;
        }
    }

    pub(in super::super) fn settings(&mut self, ui: &mut Ui, prg: bool, skip: &mut bool) {
        let options = &mut self.review.info.options;
        ui.strong("Monkey Freeze settings");
        ui.small("Changes apply to this session.");
        ui.checkbox(&mut options.resume_save, "Resume after saving");
        if prg {
            ui.checkbox(&mut self.live_restore, "Live restore with backup")
                .on_hover_text("Freeze first, then verify a backup before replacing the paused game.");
            if self.live_restore {
                ui.checkbox(&mut options.resume_load, "Resume after live restore");
                ui.checkbox(&mut self.review_plan, "Review verified plan before loading");
            } else {
                let mut ask = options.confirm_reset && !*skip;
                if ui.checkbox(&mut ask, "Confirm before restarting to load").changed() {
                    options.confirm_reset = true;
                    *skip = !ask;
                }
            }
            ui.checkbox(&mut self.inferred_sid, "Include inferred SID writes")
                .on_hover_text("Experimental. Replaying inferred sound register writes may affect audio.");
            if self.inferred_sid {
                ui.colored_label(YELLOW, "Experimental SID replay enabled");
            }
        }
        if ui.button("Done").clicked() {
            self.settings_open = false;
        }
        ui.separator();
    }

    pub(in super::super) fn queue_load(&mut self, save: SavedGame) {
        self.board.queued = Some(Prepared::Load(save));
        self.enlarged = None;
    }
    pub(in super::super) fn pending(&self) -> bool {
        self.board.queued.is_some() || self.board.capture.is_some()
    }
    pub(in super::super) fn cancel_queue(&mut self) -> bool {
        let pending = self.pending();
        self.board.queued = None;
        self.board.capture = None;
        pending
    }
    pub(in super::super) fn begin_pause(&mut self) {
        self.controls.ready = false;
        self.board.rename = None;
        self.enlarged = None;
    }
    pub(in super::super) fn clear_candidate(&mut self) {
        self.board.loading = None;
    }
    pub(in super::super) fn mark_loaded(&mut self) {
        if let Some(path) = self.board.loading.take() {
            if let (Some(folder), Some(file)) = (path.parent(), path.file_name().and_then(|n|n.to_str())) {
                let _ = freezer::record(folder, 0, "Loaded file", file);
            }
            self.last_loaded = Some(path);
        }
    }
    pub(in super::super) fn resolve_queue(&mut self) {
        if !self.controls.ready {
            return;
        }
        match self.board.queued.take() {
            Some(Prepared::Save(i, expected)) => {
                if self.entries[i].as_ref().and_then(|e| e.digest) == expected
                    && (expected.is_some() || self.empty(i))
                {
                    self.board.capture = Some(i + 1);
                } else {
                    self.problem = Some("Slot changed. Select a save slot again.".into());
                }
            }
            Some(Prepared::Load(save)) => {
                self.request(save);
            }
            None => {}
        }
    }
    fn empty(&self, i: usize) -> bool {
        let prefix = format!("Slot{}_", i + 1);
        self.entries[i].is_none()
            && !self.history.iter().any(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
            })
    }
    pub(in super::super) fn count(&self) -> usize {
        self.entries.iter().flatten().count()
    }
    pub(in super::super) fn header(&self, ui: &mut Ui, name: &str, elapsed: u64, playing: bool) {
        let info = &self.review.info;
        ui.horizontal(|ui| {
            if let Some(tex) = &info.cover {
                let size = tex.size_vec2();
                ui.add(
                    egui::Image::new((tex.id(), size * (62. / size.x).min(84. / size.y)))
                        .corner_radius(5.),
                );
            }
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                let title = if info.title.is_empty() {
                    name.strip_suffix(".prg").unwrap_or(name)
                } else {
                    &info.title
                };
                ui.add(egui::Label::new(RichText::new(title).font(semibold(16.))).wrap())
                    .on_hover_text(name);
                if !info.metadata.is_empty() {
                    ui.small(&info.metadata);
                }
                if !info.version.is_empty() {
                    ui.weak(&info.version);
                }
            });
        });
        ui.separator();
        if playing {
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::LIGHT_GREEN, "Playing");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.monospace(format!(
                        "{:02}:{:02}:{:02}",
                        elapsed / 3600,
                        elapsed / 60 % 60,
                        elapsed % 60
                    ))
                    .on_hover_text("Session duration");
                });
            });
        }
    }
    pub(in super::super) fn playing(&mut self, ui: &mut Ui, prg: bool) {
        if let Some(q) = &self.board.queued {
            let msg = match q {
                Prepared::Save(i, _) => format!("Ready to save to Slot {}", i + 1),
                Prepared::Load(save) if quick(&save.path) => "Ready to restore quick save".into(),
                Prepared::Load(save) if recovery(&save.path) => {
                    format!("Ready to restore live backup for Slot {}", save.slot)
                }
                Prepared::Load(save) => format!("Ready to restore Slot {}", save.slot),
            };
            egui::Frame::new()
                .fill(ORANGE.gamma_multiply(0.1))
                .inner_margin(9)
                .corner_radius(7)
                .show(ui, |ui| {
                    ui.colored_label(ORANGE, msg);
                    ui.label("Press the freezer button or USB F11 to continue.");
                    if ui.button("Cancel").clicked() {
                        self.cancel_queue();
                    }
                });
        } else {
            ui.weak(if self.live_restore {
                "Press the freezer button or USB F11 to save or load."
            } else {
                "Press the freezer button or USB F11 to save. Load restarts the C64."
            });
        }
        if let Some(e) = self.problem.as_ref().or(self.scan_warning.as_ref()) {
            ui.colored_label(RED, e);
            if ui.small_button("Refresh saves").clicked() {
                freezer::changed();
                self.problem = None;
            }
        }
        let quick_load = prg && !self.pending() && self.controls.ready && self.history.iter().any(|p|quick(p))
            && ui.button("Quick load  F9").on_hover_text("Click to load the latest quick save. Press Esc to release C64 keyboard input before using F9.").clicked();
        let op = if quick_load {
            self.quick_load()
        } else {
            self.cards(ui, true, prg)
        };
        if let Some(op) = op {
            self.prepare_action(op);
            ui.scroll_to_rect(ui.min_rect(), Some(egui::Align::Min));
            ui.ctx().request_repaint();
        }
    }
    fn prepare_action(&mut self, op: Operation) {
        self.problem = None;
        self.board.rename = None;
        self.board.queued = match op {
            Operation::Capture(n, _) => Some(Prepared::Save(
                n - 1,
                self.entries[n - 1].as_ref().and_then(|e| e.digest),
            )),
            Operation::Check(path, digest, ..) => match SavedGame::inspect(&path) {
                Ok((save, _)) if digest.is_none_or(|d| d == save.digest) => {
                    if self.live_restore {
                        Some(Prepared::Load(save))
                    } else {
                        self.cold_request = Some(save);
                        None
                    }
                }
                _ => {
                    self.problem = Some("Cannot verify this save. Refresh Saved Games.".into());
                    None
                }
            },
            _ => None,
        };
    }
    fn quick_load(&self) -> Option<Operation> {
        self.history
            .iter()
            .find(|p| quick(p))
            .map(|p| Operation::Check(p.clone(), None, None, false))
    }
    pub(in super::super) fn quick_shortcut(&mut self, ui: &Ui) -> bool {
        if self.pending()
            || !self.controls.ready
            || self.board.rename.is_some()
            || self.previewing()
            || ui.ctx().egui_wants_keyboard_input()
        {
            return false;
        }
        if !pause::key(ui.ctx(), egui::Key::F9) {
            return false;
        }
        let Some(op) = self.quick_load() else {
            return false;
        };
        self.prepare_action(op);
        true
    }
    pub(super) fn cards(&mut self, ui: &mut Ui, playing: bool, prg: bool) -> Option<Operation> {
        if !self.controls.ready {
            ui.spinner();
            return None;
        }
        let mut op = None;
        let mut zoom = None;
        let first = (0..GAME_SLOTS).find(|&i| self.empty(i));
        ui.add_space(6.);
        heading(
            ui,
            "Saved games",
            format!("{} / {}", self.count(), GAME_SLOTS),
        );
        let moved = self.board.selected != self.controls.selected;
        self.board.selected = self.controls.selected;
        for (i, entry) in self.entries.iter_mut().enumerate() {
            let Some(e) = entry else { continue };
            let slot = i + 1;
            let loaded = self.last_loaded.as_ref() == Some(&e.path);
            let queued = match &self.board.queued {
                Some(Prepared::Load(s)) => s.path == e.path,
                Some(Prepared::Save(n, _)) => *n == i,
                None => false,
            };
            let focus = !playing && self.controls.selected == i;
            if focus && moved {
                ui.scroll_to_cursor(Some(egui::Align::Center));
            }
            let border = if queued || focus {
                ORANGE
            } else if loaded {
                egui::Color32::LIGHT_GREEN
            } else {
                theme::BORDER()
            };
            ui.push_id(&e.path, |ui| {
                egui::Frame::new()
                    .fill(NAV_BG())
                    .stroke(egui::Stroke::new(1., border))
                    .corner_radius(8)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing = vec2(5., 4.);
                        let w = (ui.available_width() - 162.).clamp(44., 106.);
                        ui.horizontal(|ui| {
                            if e.rgb.len() == 160 * 120 * 3 {
                                let tex = e.texture.get_or_insert_with(|| {
                                    ui.ctx().load_texture(
                                        "dashboard-slot",
                                        egui::ColorImage::from_rgb([160, 120], &e.rgb),
                                        egui::TextureOptions::NEAREST,
                                    )
                                });
                                if ui
                                    .add(
                                        egui::Image::new((tex.id(), vec2(w, w * 0.75)))
                                            .corner_radius(4.)
                                            .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::ZoomIn)
                                    .on_hover_text("Enlarge screenshot")
                                    .clicked()
                                {
                                    zoom = Some(i);
                                }
                            }
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());
                                let label = if e.nickname.is_empty() {
                                    format!("Slot {slot}")
                                } else {
                                    format!("{slot} · {}", e.nickname)
                                };
                                ui.horizontal(|ui| {
                                    let name = ui
                                        .add_sized(
                                            vec2((ui.available_width() - 36.).max(32.), 18.),
                                            egui::Label::new(RichText::new(&label).strong())
                                                .truncate()
                                                .sense(Sense::click()),
                                        )
                                        .on_hover_text("Inspect verified save");
                                    if name.clicked() {
                                        self.board.details = if self.board.details == Some(i) {
                                            None
                                        } else {
                                            Some(i)
                                        };
                                    }
                                    if icon_btn(ui, Glyph::Pencil, TEXT_SOFT(), "Rename slot")
                                        .clicked()
                                    {
                                        self.board.rename = Some((i, e.nickname.clone()));
                                    }
                                });
                                if let Some((date, _)) = &e.details {
                                    ui.small(stamp(date)).on_hover_text(date);
                                }
                                if playing || loaded {
                                    ui.label(
                                        RichText::new(if loaded {
                                            "Last loaded"
                                        } else {
                                            "File verified"
                                        })
                                        .small()
                                        .color(egui::Color32::LIGHT_GREEN),
                                    );
                                }
                                ui.horizontal_wrapped(|ui| {
                                    let save = tr!("Сохранить", "Save");
                                    if prg
                                        && ui
                                            .button(tr!("Загрузить", "Load"))
                                            .on_hover_text(if !self.live_restore {
                                                "Restart the C64 from this save without freezing"
                                            } else if playing {
                                                "Review on the next physical freeze"
                                            } else {
                                                "Review this save"
                                            })
                                            .clicked()
                                    {
                                        op = Some(Operation::Check(
                                            e.path.clone(),
                                            e.digest,
                                            None,
                                            self.inferred_sid,
                                        ));
                                    }
                                    if ui
                                        .button(save)
                                        .on_hover_text(if playing {
                                            "Save on the next physical freeze"
                                        } else {
                                            "Save a new generation"
                                        })
                                        .clicked()
                                    {
                                        op = Some(Operation::Capture(slot, None));
                                    }
                                });
                            });
                        });
                        if self.board.details == Some(i) {
                            ui.label(&e.hardware);
                            ui.monospace(format!("PC ${:04X} · CRC {:04X}", e.pc, e.crc));
                            if let Some((_, report)) = &e.details {
                                if ui.small_button("Copy report").clicked() {
                                    ui.ctx().copy_text(report.clone());
                                }
                                ui.small(report);
                            }
                        }
                        if let Some((idx, name)) = &mut self.board.rename
                            && *idx == i
                        {
                            ui.add(
                                egui::TextEdit::singleline(name)
                                    .char_limit(64)
                                    .hint_text("Slot name")
                                    .desired_width(ui.available_width()),
                            );
                            let mut done = false;
                            ui.horizontal(|ui| {
                                if ui.button("Apply").clicked()
                                    && let Some(folder) = e.path.parent()
                                {
                                    match freezer::record(folder, slot as u8, "Name", name.trim()) {
                                        Ok(()) => {
                                            e.nickname = name.trim().into();
                                            done = true;
                                        }
                                        Err(err) => self.problem = Some(err),
                                    }
                                }
                                done |= ui.button("Cancel").clicked();
                            });
                            if done {
                                self.board.rename = None;
                            }
                        }
                    });
            });
        }
        if let Some(i) = first {
            let selected = self.controls.selected;
            let n = if !playing && self.empty(selected) {
                selected
            } else {
                i
            };
            if ui
                    .add_sized(
                        vec2(ui.available_width(), 30.),
                        egui::Button::new(format!("+  Save to empty Slot {}", n + 1)),
                    )
                    .on_hover_text("Save to an empty slot")
                    .clicked()
            {
                op = Some(Operation::Capture(n + 1, None));
            }
        }
        if prg {
            if ui
                .add_sized(
                    vec2(ui.available_width(), 30.),
                    egui::Button::new("Manage saves"),
                )
                .on_hover_text("Browse saved games and save history")
                .clicked()
            {
                self.controls.library = true;
            }
        }
        if let Some(i) = zoom {
            self.enlarge(ui.ctx(), i);
        }
        self.show_preview(ui.ctx());
        op
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prepared_save_requires_fresh_slots_and_unchanged_target() {
        let mut panel = Panel::default();
        panel.board.queued = Some(Prepared::Save(0, None));
        assert!(panel.cancel_queue());
        panel.resolve_queue();
        assert!(!panel.pending());
        panel.board.queued = Some(Prepared::Save(0, None));
        panel.begin_pause();
        panel.resolve_queue();
        assert!(panel.board.capture.is_none());
        panel.history.push("Slot1_new.mfreeze".into());
        panel.refresh(Default::default());
        panel.resolve_queue();
        assert!(!panel.pending());
        assert!(panel.problem.is_some());
        panel.board.queued = Some(Prepared::Save(1, None));
        panel.refresh(Default::default());
        panel.resolve_queue();
        assert_eq!(panel.board.capture.take(), Some(2));
        panel.resolve_queue();
        assert!(!panel.pending());
    }
}
