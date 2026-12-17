//! Shared checkpoint controls for the shelf dialog and the narrow inspector.
use super::*;
use crate::app::games::panels;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_window_keeps_capture_and_history_actions_in_bounds() {
        for size in [vec2(740., 540.), vec2(1000., 740.), vec2(1440., 900.)] {
            let mut states = States::default();
            states.game_label = "Long Frogger edition ".repeat(18);
            states.selected = Some("Frogger/test".into());
            states.prg = true;
            states.show = true;
            for i in 0..7 {
                states.slots.push(Slot {
                    dir: format!("test/{i}").into(),
                    time: 1797376951092306,
                    info: Info {
                        name: "Checkpoint ".repeat(8),
                        quick: false,
                        replay: i % 2 == 0,
                        disk: i == 0,
                        digest: String::new(),
                        memory: match i {
                            1 => Some(CheckpointMemory::Reu(131072)),
                            3 => Some(CheckpointMemory::GeoRam(131072)),
                            _ => None,
                        },
                    },
                });
            }
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, &Default::default());
            let mut visible = HashSet::new();
            for _ in 0..4 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                        ..Default::default()
                    },
                    |ui| states.dialogs(ui, None),
                );
                out.textures_delta.clear();
                visible.clear();
                for item in out.shapes {
                    if let egui::Shape::Text(t) = item.shape {
                        let rect = Rect::from_min_size(t.pos, t.galley.size());
                        if item.clip_rect.contains_rect(rect)
                            && rect.right() <= size.x
                            && rect.bottom() <= size.y
                        {
                            visible.insert(t.galley.job.text.clone());
                        }
                    }
                }
            }
            for label in [
                "Save states",
                "Save state",
                "Saved checkpoints (7)",
                "REU · 128 KiB",
                "Load",
                "Rename",
                "Export…",
                "Delete…",
            ] {
                assert!(
                    visible.contains(label),
                    "{size:?} missing {label}: {visible:?}"
                );
            }
        }
    }
}

impl States {
    pub(in crate::app::games) fn panel(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>) {
        ui.spacing_mut().item_spacing.y = 9.;
        self.capture_panel(ui, target);
        self.history(ui, target);
    }

    fn capture_panel(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>) {
        let Some(dir) = self.selected.clone() else {
            return;
        };
        let frogger = is_frogger(&dir);
        if self.manual_available() {
            panels::section(ui, Glyph::Microchip, "Action Replay", |ui| {
                self.manual_controls(ui, target, &dir);
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("Import two-part D64…"))
                    .on_hover_text(
                        "Choose a trusted Action Replay v5 disk containing MCSAVE and 1MCSAVE.",
                    )
                    .clicked()
                    && let Some(path) = pick::checkpoint_disk(false)
                {
                    let root = dir.clone();
                    self.message = "Checking both backup files…".into();
                    self.worker = Some(std::thread::spawn(move || import_disk(&root, &path)));
                }
            });
        }
        let active = target.is_some_and(|t| self.replay_active(&dir, t));
        let busy = self.busy();
        if active || !replay_only(&dir) {
            panels::section(
                ui,
                Glyph::Camera,
                if active {
                    "New checkpoint"
                } else {
                    "Native checkpoint"
                },
                |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.name)
                                .desired_width(f32::INFINITY)
                                .hint_text("Name (optional)")
                                .char_limit(60),
                        );
                        let button = egui::Button::new(
                            RichText::new("Save state")
                                .strong()
                                .color(theme::on_accent(BLUE())),
                        )
                        .fill(BLUE())
                        .min_size(vec2(ui.available_width(), 34.));
                        if ui
                            .add_enabled(target.is_some(), button)
                            .on_disabled_hover_text("Connect the matching Ultimate first.")
                            .clicked()
                            && let Some(t) = target
                        {
                            let name = if self.name.trim().is_empty() {
                                chrono::Local::now()
                                    .format(if active {
                                        "Action Replay %Y-%m-%d %H.%M.%S"
                                    } else if frogger {
                                        "Frogger %Y-%m-%d %H.%M.%S"
                                    } else {
                                        "Wizball %Y-%m-%d %H.%M.%S"
                                    })
                                    .to_string()
                            } else {
                                self.name.trim().to_owned()
                            };
                            self.request = Some(Capture {
                                root: dir.clone(),
                                target: t.clone(),
                                name,
                                quick: false,
                            });
                            ui.ctx().request_repaint();
                        }
                    });
                    if !busy {
                        ui.small("Leave the name blank to use the date and time.");
                    }
                },
            );
        }
        if busy || !self.message.is_empty() {
            egui::Frame::new()
                .fill(BLUE_SOFT())
                .corner_radius(8.)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        if busy {
                            ui.spinner();
                        }
                        if self.waiting
                            && ui.button("Cancel wait").clicked()
                            && let Some(cancel) = &self.cancel
                        {
                            cancel.store(true, Ordering::Relaxed);
                        }
                    });
                    if self.expansion.active() {
                        if let Some((done, total)) = self.expansion.bytes
                            && total > 0
                        {
                            ui.add(
                                egui::ProgressBar::new(done as f32 / total as f32)
                                    .show_percentage(),
                            );
                        }
                        if let Some(path) = &self.expansion.backup {
                            ui.small(format!("Backup · {path}"));
                        }
                        if let Some(cancel) = &self.cancel
                            && !self.expansion.finishing
                        {
                            if cancel.load(Ordering::Relaxed) {
                                ui.small("Cancelling…");
                            } else if ui.button("Cancel transfer").clicked() {
                                cancel.store(true, Ordering::Relaxed);
                            }
                        }
                    }
                    if !self.message.is_empty() {
                        ui.label(&self.message);
                    }
                });
        }
        if !active && (self.prg || !replay_only(&dir)) {
            panels::section(ui, Glyph::Gear, "Capture options", |ui| {
                if self.prg {
                    ui.collapsing("Launch with a local Action Replay CRT", |ui| {
                        ui.small(
                            "PAL · Single-load BASIC PRG · Drive A (1541, device 8) must be empty.",
                        );
                        self.cartridge_controls(ui);
                        if let Some(Err(error)) = &self.program_result {
                            ui.colored_label(RED, error);
                        }
                        if self.can_launch() {
                            self.play_replay(ui, target);
                        }
                    });

                    if frogger {
                        ui.separator();
                    }
                }
                if let Some(game) = native_game(&dir) {
                    ui.small("Start a PAL OneLoad64 round. Saves include active REU or GeoRAM on a cartridge-free Ultimate. Disabled expansion uses CRT.");
                    ui.horizontal_wrapped(|ui| {
                        let title = game.title();
                        if ui
                            .add_enabled(
                                target.is_some() && !self.busy(),
                                egui::Button::new("Check compatibility"),
                            )
                            .on_hover_text("Check the running game without writing to the C64")
                            .clicked()
                            && let Some(t) = target.cloned()
                        {
                            self.message = format!("Checking {title}…");
                            self.worker = Some(std::thread::spawn(move || {
                                t.client.game_memory(game).map(|memory| match memory {
                                    Some(m) => format!("Compatible {title} · {} · Capture verifies the expansion.", m.label()),
                                    None => format!("Compatible {title} · CRT save"),
                                })
                            }));
                        }
                        if ui
                            .add_enabled(!busy, egui::Button::new("Import save…"))
                            .clicked()
                            && let Some(path) = pick::native_save(None)
                        {
                            self.message = "Checking freeze…".into();
                            self.worker = Some(std::thread::spawn(move || import(&dir, &path)));
                        }
                    });
                }
            });
        }
    }

    fn history(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>) {
        panels::section(
            ui,
            Glyph::Archive,
            &format!("Saved checkpoints ({})", self.slots.len()),
            |ui| {
                if self.slots.is_empty() {
                    ui.add_space(8.);
                    ui.strong("No saves for this version yet");
                    ui.weak("Open Live View before saving to include a screenshot.");
                    return;
                }
                ui.add_enabled_ui(!self.busy(), |ui| {
                    for slot in &self.slots {
                        ui.push_id(&slot.dir, |ui| {
                            egui::Frame::new()
                                .fill(TRACK())
                                .corner_radius(8.)
                                .inner_margin(10)
                                .show(ui, |ui| {
                                    Self::slot_card(
                                        ui,
                                        target,
                                        slot,
                                        &mut self.thumbs,
                                        &mut self.prompt,
                                        &mut self.message,
                                    );
                                });
                        });
                    }
                });
            },
        );
    }

    fn slot_card(
        ui: &mut Ui,
        target: Option<&UltimateTarget>,
        slot: &Slot,
        thumbs: &mut HashMap<PathBuf, Option<egui::TextureHandle>>,
        prompt: &mut Option<Prompt>,
        message: &mut String,
    ) {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let texture = thumbs.entry(slot.dir.clone()).or_insert_with(|| {
                if !slot.dir.join("preview.png").is_file() {
                    return None;
                }
                thumbnail(&slot.dir.join("preview.png"), None)
                    .ok()
                    .map(|img| {
                        ui.ctx()
                            .load_texture("save-preview", img, egui::TextureOptions::LINEAR)
                    })
            });

            let size = vec2(88., 66.);
            if let Some(tex) = texture {
                ui.image((tex.id(), size));
            } else {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                ui.painter().rect_filled(rect, 6., NAV_BG());
                icons::glyph(
                    ui.painter(),
                    Rect::from_center_size(rect.center(), vec2(26., 26.)),
                    Glyph::Game,
                    TEXT_SOFT(),
                );
            }
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.;
                ui.add(
                    egui::Label::new(RichText::new(&slot.info.name).font(semibold(15.))).truncate(),
                )
                .on_hover_text(&slot.info.name);
                let label;
                let kind = if let Some(memory) = slot.info.memory {
                    label = memory.label();
                    label.as_str()
                } else if slot.info.disk {
                    "Action Replay · D64 (2 parts)"
                } else if slot.info.replay {
                    "Action Replay · PRG"
                } else {
                    "Native · CRT"
                };
                ui.label(RichText::new(kind).small().color(TEAL));
                if let Some(stamp) = chrono::DateTime::from_timestamp_micros(slot.time) {
                    ui.small(
                        stamp
                            .with_timezone(&chrono::Local)
                            .format("%d %b %Y · %H:%M:%S")
                            .to_string(),
                    );
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 9.;
            if ui
                .add_enabled(
                    target.is_some(),
                    egui::Button::new(RichText::new("Load").strong().color(BLUE()))
                        .fill(BLUE_SOFT()),
                )
                .clicked()
                && let Some(t) = target
            {
                *prompt = Some(Prompt::Load(slot.clone(), t.clone()))
            }
            if ui.button("Rename").clicked() {
                *prompt = Some(Prompt::Rename(slot.clone(), slot.info.name.clone()))
            }
            if ui.button("Export…").clicked()
                && let Some(path) = (if let Some(m) = slot.info.memory {
                    pick::native_save(Some(m))
                } else if slot.info.disk {
                    pick::checkpoint_disk(true)
                } else if slot.info.replay {
                    pick::checkpoint_prg_save()
                } else {
                    pick::checkpoint_file(true)
                })
            {
                *message = slot
                    .export(&path)
                    .map(|_| "Checkpoint exported".into())
                    .unwrap_or_else(|e| e);
            }
            if ui.button(RichText::new("Delete…").color(RED)).clicked() {
                *prompt = Some(Prompt::Delete(slot.clone()))
            }
        });
    }

    pub(super) fn save_window(&mut self, ui: &mut Ui, target: Option<&UltimateTarget>) {
        let bounds = ui.ctx().content_rect();
        let width = (bounds.width() - 64.).clamp(300., 960.);
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 9.;
        if panels::header(ui, Glyph::Drive, "Save states", &self.game_label) {
            self.show = false;
        }
        let height = (bounds.height() - 142.).clamp(185., 600.);
        let scroll = |id| {
            egui::ScrollArea::vertical()
                .id_salt(id)
                .max_height(height)
                .auto_shrink([false, true])
        };
        if width >= 670. {
            ui.columns(2, |cols| {
                scroll("save-controls").show(&mut cols[0], |ui| self.capture_panel(ui, target));
                scroll("save-history").show(&mut cols[1], |ui| self.history(ui, target));
            });
        } else {
            scroll("save-stack").show(ui, |ui| self.panel(ui, target));
        }
    }
}
