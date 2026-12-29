use super::*;

fn icon(ui: &mut Ui, glyph: Glyph, tint: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
    icons::glyph(ui.painter(), r, glyph, tint);
}

fn device(ui: &mut Ui, target: &UltimateTarget) {
    let tint = workspace::device_color(target);
    ui.horizontal(|ui| {
        icon(ui, Glyph::Microchip, tint);
        ui.add(egui::Label::new(RichText::new(&target.name).strong().color(tint)).truncate())
            .on_hover_text(ultimate::target_label(target));
    });
}

fn details(ui: &mut Ui, target: &UltimateTarget) {
    let line = crate::app::transfer_dialog::device_status(&target.client.protection_details())
        .unwrap_or_else(|| "ID unavailable".into());
    let tint = if verified(target).is_ok() {
        TEXT_SOFT()
    } else {
        YELLOW
    };
    ui.add(egui::Label::new(RichText::new(&line).small().color(tint)).truncate())
        .on_hover_text(line);
}

impl Review {
    fn route(&mut self, ui: &mut Ui, targets: &[UltimateTarget]) {
        let spacing = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 36.;
        ui.columns(2, |cols| {
            for column in cols.iter_mut() {
                column.spacing_mut().item_spacing.x = spacing;
            }
            let from = panels::surface()
                .inner_margin(10)
                .show(&mut cols[0], |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 4.;
                    ui.small("FROM");
                    if let Some(t) = &self.source {
                        device(ui, t);
                        details(ui, t);
                    } else {
                        let (glyph, title, description) = if self.game.release.is_some() {
                            (Glyph::Cloud, "Assembly64", "Online release")
                        } else {
                            (Glyph::Desktop, "This PC", "Original version")
                        };
                        ui.horizontal(|ui| {
                            icon(ui, glyph, BLUE());
                            ui.colored_label(BLUE(), RichText::new(title).strong());
                        });
                        ui.small(description);
                    }
                })
                .response
                .rect;
            let to = panels::surface()
                .inner_margin(10)
                .show(&mut cols[1], |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 4.;
                    ui.small("TO");
                    let options: Vec<_> = targets
                        .iter()
                        .filter(|t| self.source.as_ref().is_none_or(|s| !same_machine(s, t)))
                        .collect();
                    if options.len() > 1 {
                        egui::ComboBox::from_id_salt("copy-play-target")
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(
                                self.target
                                    .as_ref()
                                    .map_or("Choose an Ultimate", |t| t.name.as_str()),
                            )
                            .show_ui(ui, |ui| {
                                for t in options {
                                    let selected = self
                                        .target
                                        .as_ref()
                                        .is_some_and(|old| same_session(old, t));
                                    if ui
                                        .selectable_label(selected, ultimate::target_label(t))
                                        .clicked()
                                        && !selected
                                    {
                                        self.target = Some(t.clone());
                                        self.names_approved = false;
                                        self.parent = None;
                                        self.directory = None;
                                        self.browsing = false;
                                    }
                                }
                            });
                    } else if let Some(t) = &self.target {
                        device(ui, t);
                    } else {
                        ui.weak("No destination connected");
                    }
                    if let Some(t) = &self.target {
                        details(ui, t);
                    }
                })
                .response
                .rect;
            let center = pos2((from.right() + to.left()) * 0.5, from.center().y);
            icons::glyph(
                cols[0].painter(),
                Rect::from_center_size(center, vec2(18., 18.)),
                Glyph::ArrowRight,
                BLUE(),
            );
        });
        ui.spacing_mut().item_spacing.x = spacing;
    }

    fn inspect(&mut self, ui: &Ui) {
        if self.content.is_none() {
            let game = self.game.clone();
            let title = self.title.clone();
            self.content = Some(inspect(ui, move || Contents::load(&game, &title)));
        }
        if self.directory.is_none()
            && let Some(t) = self.target.clone()
        {
            let parent = self.parent.clone();
            self.directory = Some(inspect(ui, move || Folder::load(&t, parent)));
        }
    }

    fn browse(&mut self, ui: &mut Ui, folder: &Folder) {
        let mut next = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(folder.parent != "/", egui::Button::new("Up"))
                .clicked()
            {
                let (p, _) = folder.parent.rsplit_once('/').unwrap();
                next = Some(if p.is_empty() { "/".into() } else { p.into() });
            }
            ui.add(egui::Label::new(RichText::new(&folder.parent).strong()).truncate())
                .on_hover_text(&folder.parent);
        });
        panels::surface().inner_margin(6).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if folder.folders.is_empty() {
                ui.weak("No subfolders");
            }
            egui::ScrollArea::vertical()
                .id_salt("copy-play-folders")
                .max_height(152.)
                .show_rows(
                    ui,
                    ui.spacing().interact_size.y,
                    folder.folders.len(),
                    |ui, range| {
                        for name in &folder.folders[range] {
                            ui.horizontal(|ui| {
                                icon(ui, Glyph::Folder, YELLOW);
                                if ui
                                    .add(egui::Button::selectable(false, name).truncate())
                                    .on_hover_text(name)
                                    .clicked()
                                {
                                    next = Some(folder.child(name));
                                }
                            });
                        }
                    },
                );
        });
        if let Some(path) = next {
            self.names_approved = false;
            self.parent = Some(path);
            self.directory = None;
        }
    }

    fn destination(&mut self, ui: &mut Ui, folder: &Folder) {
        ui.strong("Destination folder");
        if self.browsing {
            self.browse(ui, folder);
        }
        ui.horizontal(|ui| {
            icon(ui, Glyph::Folder, YELLOW);
            let width = (ui.available_width() - 112.).max(84.);
            ui.allocate_ui(vec2(width, 24.), |ui| {
                let path = folder.child(&self.name);
                ui.add(egui::Label::new(format!("{path}/")).truncate())
                    .on_hover_text(path);
            });
            if self.browsing {
                if ui
                    .add_enabled(
                        folder.parent != "/" && self.directory.is_some(),
                        egui::Button::new("Use folder"),
                    )
                    .clicked()
                {
                    self.browsing = false;
                }
            } else if ui.button("Browse…").clicked() {
                self.browsing = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("New folder");
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.name)
                        .desired_width(ui.available_width())
                        .char_limit(255),
                )
                .changed()
            {
                self.names_approved = false;
            }
        });
        if !self.name.is_empty()
            && let Some(safe) = filenames::suggestion(&self.name)
        {
            ui.horizontal(|ui| {
                icon(ui, Glyph::ArrowRight, YELLOW);
                if ui.button("Use suggestion").clicked() {
                    self.name = safe.clone();
                    self.names_approved = false;
                }
                ui.add(egui::Label::new(RichText::new(&safe).color(YELLOW)).truncate())
                    .on_hover_text(&safe);
            });
        }
    }

    fn file_rows(&mut self, ui: &mut Ui, files: &Contents) {
        let online = self.game.release.is_some();
        ui.horizontal(|ui| {
            ui.strong(if online {
                "Release files"
            } else {
                "Required files"
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (count, size) = self.selected(files).fold((0, 0u64), |(n, total), i| {
                    (n + 1, total.saturating_add(i.size))
                });
                let unit = if count == 1 { "file" } else { "files" };
                ui.small(format!("{count} {unit} · {}", format_size(size)));
            });
        });
        let mut has_suggestions = false;
        panels::surface().inner_margin(9).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (pos, item) in files.items.iter().enumerate() {
                if pos != 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    if let Some(f) = item.online.as_ref().filter(|_| !item.playable) {
                        let mut selected = self.extras.contains(&f.id);
                        if ui
                            .checkbox(&mut selected, "")
                            .on_hover_text(format!("Include {}", item.name))
                            .changed()
                        {
                            self.names_approved = false;
                            if selected {
                                self.extras.insert(f.id);
                            } else {
                                self.extras.remove(&f.id);
                            }
                        }
                    } else {
                        let glyph = if disk_launch::image(&item.path) {
                            Glyph::Drive
                        } else {
                            Glyph::Document
                        };
                        workspace::tile(ui, glyph, pos);
                    }
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 94.).max(80.));
                        ui.spacing_mut().item_spacing.y = 2.;
                        let original = item
                            .online
                            .as_ref()
                            .map_or_else(|| remote::shown(&item.path), |f| f.path.clone());
                        let caption = if item.playable {
                            item.name.clone()
                        } else {
                            format!("{} · Optional", item.name)
                        };
                        ui.add(egui::Label::new(RichText::new(caption).strong()).truncate())
                            .on_hover_text(&original);
                        if online && self.show_names {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("From {original}"))
                                        .small()
                                        .color(TEXT_SOFT()),
                                )
                                .truncate(),
                            )
                            .on_hover_text(original);
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.small(format_size(item.size));
                    });
                });
                if self.included(item)
                    && let Some(safe) = filenames::suggestion(&item.name)
                {
                    has_suggestions = true;
                    let name = self.replacements.entry(item.path.clone()).or_insert(safe);
                    ui.horizontal(|ui| {
                        icon(ui, Glyph::ArrowRight, YELLOW);
                        ui.colored_label(YELLOW, "Copy as");
                        if ui
                            .add(
                                egui::TextEdit::singleline(name)
                                    .id_salt(("edition-filename", pos))
                                    .desired_width(ui.available_width())
                                    .char_limit(255),
                            )
                            .changed()
                        {
                            self.names_approved = false;
                        }
                    });
                }
            }
        });
        if has_suggestions {
            ui.small("Some names may be unreadable over FTP. Edit the copies above. Source names stay unchanged.");
            ui.checkbox(
                &mut self.names_approved,
                "Use these filenames on the Ultimate",
            );
        }
        if online
            && ui
                .link(if self.show_names {
                    "Hide original names"
                } else {
                    "Show original names"
                })
                .clicked()
        {
            self.show_names = !self.show_names;
        }
    }

    fn body(&mut self, ui: &mut Ui, lib: &Library, targets: &[UltimateTarget]) -> Action {
        self.route(ui, targets);
        let state = if lib.frozen {
            Err("Resume or close the frozen game first.".into())
        } else if lib.job.is_some() || lib.states.busy() {
            Err("Wait for the current library operation to finish.".into())
        } else {
            self.sessions(targets)
        };
        if let Err(error) = state {
            ui.colored_label(YELLOW, error);
            return Action::Wait;
        }
        self.inspect(ui);
        let directory = self.directory.clone();
        let content = self.content.clone();
        let listing = directory.as_ref().and_then(|v| v.get());
        match listing {
            Some(Ok(folder)) => self.destination(ui, folder),
            Some(Err(_)) => {
                ui.horizontal(|ui| {
                    if ui.button("Retry folder").clicked() {
                        self.directory = None;
                    }
                    if ui.button("Browse volumes").clicked() {
                        self.directory = None;
                        self.parent = Some("/".into());
                        self.browsing = true;
                    }
                });
            }
            None => {
                ui.spinner();
            }
        }
        match content.as_ref().and_then(|v| v.get()) {
            Some(Ok(files)) => self.file_rows(ui, files),
            Some(Err(_)) => {
                if ui.button("Check files again").clicked() {
                    self.extras.clear();
                    self.replacements.clear();
                    self.names_approved = false;
                    self.content = None;
                }
            }
            None => {
                ui.spinner();
            }
        }
        if let Err(reason) = self.ready(targets, &self.name) {
            ui.colored_label(YELLOW, reason);
            if let Some(Ok(folder)) = listing
                && !self.browsing
                && folder.conflict(&self.name)
            {
                let fresh = folder.fresh_name(&self.name);
                if self.ready(targets, &fresh).is_ok() {
                    ui.label(format!(
                        "Use “{fresh}” to keep the existing edition untouched."
                    ));
                    return Action::Suggest(fresh);
                }
            }
            return Action::Wait;
        }
        if self.browsing {
            return Action::Wait;
        }
        let notice = "Every selected file must match its SHA-256 check. Review launch becomes available after verification. Nothing starts automatically.";
        workspace::notice(ui, Glyph::Check, TEAL, notice);
        Action::Submit
    }

    pub(in crate::app::games) fn show(
        &mut self,
        ui: &mut Ui,
        lib: &mut Library,
        targets: &[UltimateTarget],
        cmd: &mut Option<Command>,
    ) -> bool {
        if !self.same_version(lib) {
            return true;
        }
        ui.spacing_mut().item_spacing.y = 8.;
        let count = self
            .content
            .as_ref()
            .and_then(|v| v.get()?.as_ref().ok())
            .map_or(self.game.files.len(), |c| {
                c.items.iter().filter(|f| f.playable).count()
            });
        let format = if count > 1 {
            format!("{count} × {}", ext(&self.game.files[0]))
        } else {
            self.game.format()
        };
        let origin = if self.game.release.is_some() {
            "Assembly64"
        } else {
            "Original"
        };
        let subtitle = format!("{} · {format} · {origin}", self.title);
        if panels::header(ui, Glyph::Copy, "Copy to and play", &subtitle) {
            return true;
        }
        let chrome = if workspace::wide(ui.ctx()) { 261. } else { 185. };
        let height = (ui.ctx().content_rect().height() - chrome).max(150.);
        let action = egui::ScrollArea::vertical()
            .id_salt("copy-play-review")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| self.body(ui, lib, targets))
            .inner;
        ui.separator();
        let mut close = false;
        ui.horizontal(|ui| {
            let blocked = self
                .source
                .iter()
                .chain(self.target.iter())
                .find(|t| verified(t).is_err())
                .or_else(|| {
                    self.target
                        .as_ref()
                        .filter(|t| self.writes_allowed(t).is_err())
                });
            if self.target.is_none() {
                if ui.button("Connect Ultimate…").clicked() {
                    *cmd = Some(Command::Connect);
                    close = true;
                }
            } else if let Some(t) = blocked {
                if ui.link("Device locks").clicked() {
                    *cmd = Some(Command::DeviceLocks(t.clone()));
                    close = true;
                }
            } else {
                ui.small("Verification required");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Action::Suggest(fresh) = action {
                    if panels::primary(ui, "Use new folder") {
                        self.name = fresh;
                    }
                } else if ui
                    .add_enabled_ui(matches!(action, Action::Submit), |ui| {
                        panels::primary(ui, "Copy & verify")
                    })
                    .inner
                    && let Ok(plan) = self.plan(targets)
                {
                    *cmd = Some(Command::CopyPlay(Box::new(plan)));
                    close = true;
                }
                close |= ui.button("Cancel").clicked();
            });
        });
        close
    }
}

enum Action {
    Wait,
    Suggest(String),
    Submit,
}
