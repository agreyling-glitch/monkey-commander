use super::*;

fn choice(ui: &mut Ui, selected: bool, label: &str, hint: &str, program: bool) -> bool {
    let height = if program { 42. } else { 55. };
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::RadioButton,
            ui.is_enabled(),
            selected,
            format!("{label} · {hint}"),
        )
    });
    let p = ui.painter();
    let highlighted = response.hovered() || response.has_focus();
    let color = if selected || highlighted {
        BLUE()
    } else {
        TEXT_SOFT()
    };
    p.rect_filled(
        r,
        6.,
        if selected {
            BLUE_SOFT()
        } else if highlighted {
            TRACK()
        } else {
            NAV_BG()
        },
    );
    if !program {
        p.rect_stroke(
            r,
            6.,
            Stroke::new(
                1.,
                if selected || highlighted {
                    BLUE()
                } else {
                    BORDER()
                },
            ),
            egui::StrokeKind::Inside,
        );
    } else if selected {
        p.rect_filled(Rect::from_min_size(r.min, vec2(3., height)), 2., BLUE());
    }
    let dot = r.left_center() + vec2(18., if program { 0. } else { -9. });
    p.circle_stroke(dot, 6.5, Stroke::new(1.2, color));
    if selected {
        p.circle_filled(dot, 3.5, color);
    }
    if program {
        icons::glyph(
            p,
            Rect::from_center_size(dot + vec2(28., 0.), vec2(16., 16.)),
            Glyph::Document,
            color,
        );
        let right = p.text(
            r.right_center() - vec2(12., 0.),
            Align2::RIGHT_CENTER,
            hint,
            regular(12.),
            TEXT_SOFT(),
        );
        let text = p.with_clip_rect(Rect::from_min_max(
            r.min,
            pos2(right.left() - 6., r.bottom()),
        ));
        text.text(
            dot + vec2(46., 0.),
            Align2::LEFT_CENTER,
            label,
            semibold(13.),
            TEXT(),
        );
    } else {
        p.text(
            dot + vec2(16., 0.),
            Align2::LEFT_CENTER,
            label,
            semibold(13.),
            TEXT(),
        );
        p.text(
            dot + vec2(16., 18.),
            Align2::LEFT_CENTER,
            hint,
            regular(12.),
            TEXT_SOFT(),
        );
    }
    response
        .on_hover_text(format!("{label} · {hint}"))
        .clicked()
}

impl Review {
    fn destination(&mut self, ui: &mut Ui, disks: bool, targets: &[UltimateTarget]) {
        let label = ultimate::target_label(&self.target);
        let tint = workspace::device_color(&self.target);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
            icons::glyph(ui.painter(), rect, Glyph::Microchip, tint);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - if disks { 232. } else { 12. }).max(100.));
                if !is_remote(&self.paths[self.selected]) && targets.len() > 1 {
                    egui::ComboBox::from_id_salt("one-time-library-target")
                        .width(ui.available_width())
                        .selected_text(&label)
                        .show_ui(ui, |ui| {
                            for t in targets {
                                let selected = Arc::ptr_eq(&t.client, &self.target.client);
                                if ui
                                    .selectable_label(selected, ultimate::target_label(t))
                                    .clicked()
                                    && !selected
                                {
                                    self.target = t.clone();
                                    self.refresh();
                                }
                            }
                        });
                } else {
                    ui.add(egui::Label::new(RichText::new(&label).strong().color(tint)).truncate())
                        .on_hover_text(&label);
                }
                let details = self.target.client.protection_details();
                let route = if details.wifi { "Wi-Fi" } else { "Ethernet" };
                let lock = if self.target.client.check_storage(false, false).is_err() {
                    "Storage protected"
                } else {
                    "Storage unlocked"
                };
                ui.small(format!("{route} · {lock}"));
            });
            if disks {
                let previous = self.drive;
                for drive in [Drive::A, Drive::B] {
                    let id = self
                        .check
                        .as_ref()
                        .and_then(|c| c.drive.as_ref().ok())
                        .filter(|s| s.drive == drive)
                        .and_then(|s| s.bus_id);
                    let text = id.map_or_else(
                        || format!("Drive {drive:?}"),
                        |id| format!("Drive {drive:?} · {id}"),
                    );
                    if ui
                        .add(
                            egui::Button::selectable(
                                self.drive == drive,
                                RichText::new(text).strong(),
                            )
                            .min_size(vec2(98., 32.)),
                        )
                        .clicked()
                    {
                        self.drive = drive;
                    }
                }
                if previous != self.drive {
                    self.refresh();
                }
            }
        });
    }

    fn side_rows(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.strong("Disk order");
            ui.weak("Select the starting disk");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Original order").clicked() {
                    self.order.sort_unstable();
                }
            });
        });
        let large = workspace::wide(ui.ctx());
        if large
            && let Ok(p) = device_path(&self.target, &self.paths[self.selected])
            && let Some((dir, _)) = p.rsplit_once('/')
        {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                icons::glyph(ui.painter(), r, Glyph::Folder, YELLOW);
                ui.add(egui::Label::new(format!("{dir}/")).truncate())
                    .on_hover_text(&p);
            });
        }
        let mut change = None;
        panels::surface().inner_margin(6).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.;
            for (pos, &i) in self.order.iter().enumerate() {
                ui.push_id(i, |ui| {
                    let selected = self.selected == i;
                    let issue = self.check.as_ref().and_then(|c| c.issues[i].as_deref());
                    let path = &self.paths[i];
                    let p = device_path(&self.target, path)
                        .unwrap_or_else(|_| path.display().to_string());
                    let folder = p.rsplit_once('/').map_or("", |(folder, _)| folder);
                    let name = filename(path);
                    let marked = if selected {
                        BLUE_SOFT()
                    } else {
                        Color32::TRANSPARENT
                    };
                    let row = egui::Frame::new()
                        .fill(marked)
                        .corner_radius(6.)
                        .inner_margin(if large { 9 } else { 5 })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.set_width(ui.available_width());
                                if ui.radio(selected, "").on_hover_text("Start here").clicked() {
                                    self.selected = i;
                                }
                                workspace::tile(ui, Glyph::Drive, pos);
                                let space =
                                    ui.available_width() - if issue.is_some() { 158. } else { 82. };
                                ui.vertical(|ui| {
                                    ui.set_width(space.max(90.));
                                    let caption = format!("{} · {name}", pos + 1);
                                    if ui
                                        .add(
                                            egui::Label::new(RichText::new(caption).strong())
                                                .truncate()
                                                .sense(Sense::click()),
                                        )
                                        .on_hover_text(&p)
                                        .clicked()
                                    {
                                        self.selected = i;
                                    }
                                    let subtitle = if let Some(error) = issue {
                                        RichText::new(error).color(YELLOW)
                                    } else if selected {
                                        RichText::new("Start here").color(BLUE())
                                    } else {
                                        RichText::new(format!("{folder}/")).color(TEXT_SOFT())
                                    };
                                    if ui
                                        .add(
                                            egui::Label::new(subtitle.small())
                                                .truncate()
                                                .sense(Sense::click()),
                                        )
                                        .on_hover_text(issue.unwrap_or(&p))
                                        .clicked()
                                    {
                                        self.selected = i;
                                    }
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let mut arrow = |ui: &mut Ui, allow, icon, hint, to| {
                                        if ui
                                            .add_enabled_ui(allow, |ui| {
                                                icon_btn(ui, icon, TEXT_SOFT(), hint).clicked()
                                            })
                                            .inner
                                        {
                                            change = Some((pos, to));
                                        }
                                    };
                                    arrow(
                                        ui,
                                        pos + 1 < self.order.len(),
                                        Glyph::ArrowDown,
                                        "Move down",
                                        pos + 1,
                                    );
                                    arrow(
                                        ui,
                                        pos > 0,
                                        Glyph::ArrowUp,
                                        "Move up",
                                        pos.saturating_sub(1),
                                    );
                                    if issue.is_some()
                                        && self.edition.is_none()
                                        && ui.button("Locate…").clicked()
                                    {
                                        self.locate = Some(locate::Picker::new(i, p.clone()));
                                    }
                                });
                            });
                        })
                        .response
                        .rect;
                    if selected {
                        ui.painter().rect_filled(
                            Rect::from_min_size(row.min, vec2(3., row.height())),
                            2.,
                            BLUE(),
                        );
                    }
                });
            }
        });
        if let Some((from, to)) = change {
            self.order.swap(from, to);
        }
        workspace::notice(
            ui,
            Glyph::Check,
            TEAL,
            &format!(
                "Start set mounts {} read-only without resetting. Choose Mount & run to select a program.",
                filename(&self.paths[self.selected])
            ),
        );
    }

    fn program_rows(&mut self, ui: &mut Ui) {
        let path = &self.paths[self.selected];
        let old = self.selected;
        if self.paths.len() > 1 {
            let n = self.order.iter().position(|&i| i == old).unwrap() + 1;
            ui.horizontal(|ui| {
                ui.strong("Starting disk");
                egui::ComboBox::from_id_salt("library-starting-side")
                    .width((ui.available_width() - 4.).max(120.))
                    .selected_text(format!("{n} · {}", filename(path)))
                    .show_ui(ui, |ui| {
                        for (pos, &i) in self.order.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.selected,
                                i,
                                format!("{} · {}", pos + 1, filename(&self.paths[i])),
                            )
                            .on_hover_text(self.paths[i].display().to_string());
                        }
                    });
            });
        } else {
            ui.add(egui::Label::new(RichText::new(filename(path)).strong()).truncate())
                .on_hover_text(path.display().to_string());
        }
        let supported = DiskFormat::for_path(&self.paths[self.selected]).is_some();
        let empty = old == self.selected
            && matches!(
                self.check.as_ref().and_then(|c| c.preview.as_ref()),
                Some(Ok(p)) if p.programs.is_empty()
            );
        let run = self.run;
        if !supported {
            self.run = false;
        }
        ui.columns(2, |cols| {
            if choice(
                &mut cols[0],
                !self.run,
                "Mount only",
                "Read-only · No reset",
                false,
            ) {
                self.run = false;
            }
            cols[1].add_enabled_ui(supported && !empty, |ui| {
                if choice(
                    ui,
                    self.run,
                    "Mount & run",
                    "Choose a PRG · Resets C64",
                    false,
                ) {
                    self.run = true;
                }
            });
        });
        if old != self.selected || run != self.run {
            self.refresh();
        }
        if !self.run {
            if empty {
                ui.small("This disk has no readable PRG. You can still mount it.");
            } else if !supported {
                ui.small("Program selection requires a D64, D71 or D81 disk.");
            }
            return;
        }
        let Some(preview) = self.check.as_ref().and_then(|check| check.preview.as_ref()) else {
            return;
        };
        match preview {
            Err(error) => {
                ui.colored_label(YELLOW, error);
            }
            Ok(data) => {
                ui.strong(format!("Program to run · {}", data.programs.len()));
                panels::surface().inner_margin(3).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 1.;
                    egui::ScrollArea::vertical()
                        .id_salt("program-slots")
                        .max_height(158.)
                        .show(ui, |ui| {
                            for (index, program) in data.programs.iter().enumerate() {
                                let name = program.display_name();
                                let size = format!("PRG {} · {} bytes", index + 1, program.size);
                                if choice(ui, self.slot == Some(program.slot), name, &size, true) {
                                    self.slot = Some(program.slot);
                                }
                            }
                        });
                });
                if let Some((index, p)) = data
                    .programs
                    .iter()
                    .enumerate()
                    .find(|(_, p)| Some(p.slot) == self.slot)
                {
                    workspace::notice(
                        ui,
                        Glyph::Refresh,
                        YELLOW,
                        &format!(
                            "Resets {} and runs {} (PRG {}) from Drive {:?}. Unsaved progress will be lost.",
                            self.target.name,
                            p.display_name(),
                            index + 1,
                            self.drive
                        ),
                    );
                }
            }
        }
    }

    fn buttons(&mut self, ui: &mut Ui, lib: &mut Library) -> bool {
        let action = if self.editor && self.current() == Some(self.selected) {
            Action::Join
        } else if self.run {
            Action::Run
        } else {
            Action::Mount
        };
        let error = self.ready(action).err();
        if let Some(problem) = self.problem.as_ref().or(error.as_ref()) {
            ui.colored_label(
                if self.checking.is_some() {
                    TEXT_SOFT()
                } else {
                    YELLOW
                },
                problem,
            );
        } else if let Some(i) = self.current().filter(|_| self.editor) {
            let name = filename(&self.paths[i]);
            if action == Action::Join {
                ui.colored_label(
                    TEAL,
                    format!("{name} is mounted read-only. Join without remounting or resetting."),
                );
            } else {
                ui.colored_label(
                    YELLOW,
                    format!("Starting replaces {name}. Select it to join the current disk."),
                );
            }
        } else if self.editor {
            ui.colored_label(TEAL, format!("{} disks ready", self.paths.len()));
        } else if let Some(d) = self
            .check
            .as_ref()
            .and_then(|c| c.drive.as_ref().ok())
            .filter(|d| !d.image_file.is_empty())
        {
            ui.weak(format!("Replaces the read-only disk · {}", d.image_file));
        }
        match self.action_bar(
            ui,
            &lib.db.games[self.index],
            action,
            error.is_none(),
            false,
        ) {
            Bar::Cancel => true,
            Bar::Confirm => match self.submit(lib, action) {
                Ok(()) => true,
                Err(e) => {
                    self.problem = Some(e);
                    false
                }
            },
            _ => false,
        }
    }

    pub(super) fn action_bar(
        &mut self,
        ui: &mut Ui,
        game: &Game,
        action: Action,
        ready: bool,
        first: bool,
    ) -> Bar {
        ui.separator();
        let mut requested = Bar::Stay;
        let compact = ui.available_width() < if first { 510. } else { 420. };
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 34.),
            Layout::left_to_right(Align::Center).with_main_wrap(compact),
            |ui| {
                if icon_btn(ui, Glyph::Refresh, TEXT_SOFT(), "Refresh drive and disks").clicked() {
                    if self.checking.is_none() {
                        self.refresh();
                    }
                }
                if ui.button("Cancel").clicked() {
                    return Bar::Cancel;
                }
                if compact {
                    ui.end_row();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let caption = if action == Action::Join {
                        "Join current"
                    } else if self.editor {
                        "Start set"
                    } else if self.run {
                        "Reset & run"
                    } else {
                        "Mount only"
                    };
                    if ui
                        .add_enabled_ui(ready && self.check.is_some(), |ui| {
                            panels::primary(ui, caption)
                        })
                        .inner
                    {
                        requested = Bar::Confirm;
                    }
                    if self.editor && action != Action::Join {
                        let run = DiskFormat::for_path(&self.paths[self.selected]).is_some();
                        if ui
                            .add_enabled(
                                run && ready,
                                egui::Button::new("Mount & run…").min_size(vec2(110., 34.)),
                            )
                            .clicked()
                        {
                            self.switch_page(false, game);
                        }
                        if first
                            && ui
                                .add_enabled(ready, egui::Button::new("Mount first disk"))
                                .clicked()
                        {
                            requested = Bar::First;
                        }
                    } else if !self.editor && (self.set || grouped(game)) {
                        let label = if self.set {
                            "Back to disk order"
                        } else {
                            "Use as disk set"
                        };
                        if ui.link(label).clicked() {
                            self.switch_page(true, game);
                        }
                    }
                });
                requested
            },
        )
        .inner
    }

    pub(in crate::app::games) fn show(
        &mut self,
        ui: &mut Ui,
        lib: &mut Library,
        targets: &[UltimateTarget],
        cmd: &mut Option<Command>,
    ) -> bool {
        if self.index != lib.selected || lib.db.games[self.index].files != self.original {
            return true;
        }
        let game = &lib.db.games[self.index];
        let prg = ext(&self.original[self.selected]) == "PRG";
        if self.header(ui, &lib.index.title(self.index).name, game) {
            return true;
        }
        if self.edition.is_some() {
            ui.colored_label(TEAL, "Verified copy · The original version stays selected.");
            if !self.editor
                && let Some((_, path)) = url::split(&self.paths[self.selected])
            {
                ui.add(egui::Label::new(&path).truncate())
                    .on_hover_text(&path);
            }
        }
        let active = targets.iter().any(|t| {
            t.site == self.target.site
                && t.http_port == self.target.http_port
                && Arc::ptr_eq(&t.client, &self.target.client)
        });
        let blocked = if !active {
            Some("The connection changed. Reopen the selection.")
        } else if lib.frozen {
            Some("Resume the paused game first.")
        } else if lib.job.is_some() || lib.states.busy() {
            Some("Wait for the current operation to finish.")
        } else if !prg
            && is_remote(&self.paths[self.selected])
            && self.target.client.protection_details().state != Identity::Verified
        {
            Some("Verify this Ultimate's device ID before using its disk images.")
        } else {
            None
        };
        if let Some(reason) = blocked {
            ui.colored_label(YELLOW, reason);
            return ui.button("Close").clicked();
        }
        if prg {
            self.destination(ui, false, targets);
            ui.strong(filename(&self.paths[self.selected]));
            ui.horizontal(|ui| {
                let _ = ui.radio(true, "Run program");
                ui.add_enabled(false, egui::RadioButton::new(false, "Load only"));
            });
            ui.weak("Load only is unavailable because support has not been confirmed for this Ultimate.");
            ui.colored_label(
                YELLOW,
                format!(
                    "Running this program can reset {}. Save any progress first.",
                    self.target.name
                ),
            );
            if panels::primary(ui, "Run program") {
                if let Some(edition) = self.edition.clone() {
                    let path = self.paths[self.selected].clone();
                    let target = self.target.clone();
                    let index = self.index;
                    lib.job = Some(std::thread::spawn(move || {
                        edition.check_launch()?;
                        let bytes = edition.launch_bytes(&path)?;
                        let source = MediaSource::Memory {
                            path: filename(&path).into(),
                            bytes,
                        };
                        target.client.perform(MediaAction::RunPrg, &source)?;
                        Ok(Reply::Played(index, false, target, false, None, None))
                    }));
                } else {
                    lib.play_selected(Some(&self.target), true, cmd);
                }
                return true;
            }
            return ui.button("Cancel").clicked();
        }
        if !self.content(
            ui,
            game,
            targets,
            if self.edition.is_some() { 54. } else { 0. },
        ) {
            return false;
        }
        ui.add_enabled_ui(self.checking.is_none(), |ui| self.buttons(ui, lib))
            .inner
    }

    pub(super) fn header(&self, ui: &mut Ui, name: &str, game: &Game) -> bool {
        let subtitle = format!("{name} · {}", game.format());
        let (icon, caption) = if self.editor {
            (Glyph::Drive, "Use as disk set")
        } else {
            (Glyph::Resume, "Play on")
        };
        ui.spacing_mut().item_spacing.y = 8.;
        panels::header(ui, icon, caption, &subtitle)
    }

    // Both entry points use the same drive, disk order, Locate and program controls.
    pub(super) fn content(
        &mut self,
        ui: &mut Ui,
        game: &Game,
        targets: &[UltimateTarget],
        reserve: f32,
    ) -> bool {
        if let Some(picker) = &mut self.locate {
            if let Some(path) = picker.show(ui, &self.target, &self.paths) {
                if let Some(path) = path {
                    self.paths[picker.index] = path;
                    self.refresh();
                }
                self.locate = None;
            }
            return false;
        }
        self.poll(game, ui.ctx());
        let busy = self.checking.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            self.destination(ui, true, targets);
            let chrome = if workspace::wide(ui.ctx()) {
                349.
            } else {
                276.
            };
            let height = (ui.ctx().content_rect().height() - chrome - reserve).max(114.);
            egui::ScrollArea::vertical()
                .id_salt("library-disk-review")
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if self.editor {
                        self.side_rows(ui);
                    } else {
                        self.program_rows(ui);
                    }
                });
        });
        true
    }
}
