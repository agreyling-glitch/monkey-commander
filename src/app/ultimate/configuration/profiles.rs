use super::*;

#[derive(Default, PartialEq, Clone, Copy)]
enum Filter {
    #[default]
    All,
    Saved,
    Recovery,
}

#[derive(Default)]
pub(super) struct Browser {
    filter: Filter,
    dialog: Option<Dialog>,
    pub(super) compare_saved: bool,
}

enum Dialog {
    Storage,
    Edit {
        title: &'static str,
        source: Option<Box<Snapshot>>,
        overwrite: Option<PathBuf>,
        name: String,
        description: String,
        error: String,
    },
}

impl Dialog {
    fn edit(title: &'static str, source: Option<Snapshot>, overwrite: Option<PathBuf>) -> Self {
        let mut name = source.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        if title == "Duplicate" {
            name.push_str(" copy");
        }
        if source.as_ref().is_some_and(is_recovery) {
            name.clear();
        }
        let description = source
            .as_ref()
            .map(|s| s.description.clone())
            .unwrap_or_default();
        Self::Edit {
            title,
            source: source.map(Box::new),
            overwrite,
            name,
            description,
            error: String::new(),
        }
    }
}

enum Action {
    Compare,
    Copy,
    Rename,
    Export,
    Delete,
}

impl Configuration {
    pub(super) fn profiles(&mut self, ui: &mut Ui, local: &Local, owner: isize) {
        let width = ui.available_width();
        let recovery = self.library.iter().filter(|(_, s)| is_recovery(s)).count();
        let saved = self.library.len() - recovery;
        ui.horizontal(|ui| {
            if tool(
                ui,
                Glyph::ArrowLeft,
                if width > 510. { "Settings" } else { "" },
                true,
                false,
            )
            .on_hover_text("Back to settings")
            .clicked()
            {
                self.page = Page::All;
            }
            ui.heading("Profiles");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tool(ui, Glyph::Plus, "New profile", self.state.is_some(), true)
                    .on_disabled_hover_text("Connect to capture current settings")
                    .clicked()
                {
                    self.profiles.dialog = Some(Dialog::edit("New profile", None, None));
                }
                if tool(
                    ui,
                    Glyph::Folder,
                    if width > 420. { "Open JSON…" } else { "" },
                    true,
                    false,
                )
                .on_hover_text("Import a JSON profile")
                .clicked()
                    && let Some(path) = ultimate_json(owner, false)
                {
                    match load_profile(&path) {
                        Ok(s) => {
                            self.profiles.dialog =
                                Some(Dialog::edit("Import profile", Some(s), None))
                        }
                        Err(e) => self.fail(e),
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            for (kind, label, count) in [
                (Filter::All, "All", self.library.len()),
                (Filter::Saved, "Saved", saved),
                (Filter::Recovery, "Recovery", recovery),
            ] {
                ui.selectable_value(
                    &mut self.profiles.filter,
                    kind,
                    format!("{label} · {count}"),
                );
            }
            if tool(
                ui,
                Glyph::Columns,
                if width > 500. { "Compare saved…" } else { "" },
                true,
                false,
            )
            .on_hover_text("Compare two saved profiles offline")
            .clicked()
            {
                self.profiles.compare_saved = true;
            }
            if width > 720.
                && let Some(c) = &self.state
            {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{} · FW {}",
                                c.snapshot.product, c.snapshot.firmware
                            ))
                            .small()
                            .color(TEXT_SOFT()),
                        )
                        .truncate(),
                    );
                });
            }
        });
        let filter = self.profiles.filter;
        let mut action = None;
        let height = (ui.available_height() - 38.).max(60.);
        inset_panel(ui, width, height, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            let wide = width >= 620.;
            if height > 115. {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 23.), Sense::hover());
                for (label, x) in [
                    ("Profile", r.left() + 8.),
                    ("Captured", r.right() - 312.),
                    ("Actions", r.right() - 135.),
                ] {
                    if label != "Captured" || wide {
                        ui.painter().text(
                            pos2(x, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            regular(12.),
                            TEXT_SOFT(),
                        );
                    }
                }
                ui.separator();
            }
            egui::ScrollArea::vertical()
                .id_salt(("profile-list", filter as u8))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut any = false;
                    for kind in [Filter::Saved, Filter::Recovery] {
                        if filter != Filter::All && kind != filter {
                            continue;
                        }
                        for (i, (path, s)) in self.library.iter().enumerate() {
                            if is_recovery(s) != (kind == Filter::Recovery) {
                                continue;
                            }
                            if any {
                                ui.separator();
                            }
                            any = true;
                            let active =
                                self.selected.as_ref().and_then(|(p, _)| p.as_ref()) == Some(path);
                            ui.push_id(path, |ui| {
                                if let Some(a) =
                                    profile_row(ui, path, s, self.state.as_ref(), active, wide)
                                {
                                    action = Some((i, a));
                                }
                            });
                        }
                    }
                    if !any {
                        ui.add_space(8.);
                        ui.label(match filter {
                            Filter::Recovery => "No recovery copies yet.",
                            Filter::Saved => "No saved profiles yet.",
                            Filter::All => "No profiles yet. Create one or open a JSON file.",
                        });
                    }
                });
        });
        ui.horizontal(|ui| {
            if tool(ui, Glyph::Folder, "Profile storage", true, false).clicked() {
                self.profiles.dialog = Some(Dialog::Storage);
            }
            if let Some((None, s)) = &self.selected {
                if ui
                    .button("Save as profile…")
                    .on_hover_text(&s.name)
                    .clicked()
                {
                    self.profiles.dialog =
                        Some(Dialog::edit("Save as profile", Some(s.clone()), None));
                }
                if tool(ui, Glyph::Download, "", true, false)
                    .on_hover_text(format!("Export {} as JSON", s.name))
                    .clicked()
                {
                    self.export_profile(owner, &s.clone());
                }
            } else if width > 410. {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.small(format!("{saved} saved · {recovery} recovery"));
                });
            }
        });
        if let Some((i, a)) = action {
            let (path, s) = self.library[i].clone();
            match a {
                Action::Compare => self.select(Some(path), s),
                Action::Delete => {
                    self.select(Some(path), s);
                    self.page = Page::Profiles;
                    self.confirm = Some(Confirm::Delete);
                }
                Action::Copy => {
                    self.profiles.dialog = Some(Dialog::edit(
                        if is_recovery(&s) {
                            "Save as profile"
                        } else {
                            "Duplicate"
                        },
                        Some(s),
                        None,
                    ))
                }
                Action::Rename => {
                    self.profiles.dialog = Some(Dialog::edit("Rename / edit", Some(s), Some(path)))
                }
                Action::Export => self.export_profile(owner, &s),
            }
        }
        if let Some(mut dialog) = self.profiles.dialog.take() {
            let modal = egui::Modal::new(Id::unique("profile-dialog")).show(ui.ctx(), |ui| {
                ui.set_width(width.clamp(290., 410.));
                self.profile_dialog(ui, local, &mut dialog)
            });
            if !modal.inner && !modal.should_close() {
                self.profiles.dialog = Some(dialog);
            }
        }
    }

    fn export_profile(&mut self, owner: isize, snapshot: &Snapshot) {
        if let Some(dest) = ultimate_json(owner, true) {
            match snapshot.save(&dest, true) {
                Ok(()) => {
                    self.error = false;
                    self.message = format!("Exported {}", dest.display());
                }
                Err(e) => self.fail(e),
            }
        }
    }

    fn profile_dialog(&mut self, ui: &mut Ui, local: &Local, dialog: &mut Dialog) -> bool {
        let Dialog::Edit {
            title,
            source,
            overwrite,
            name,
            description,
            error,
        } = dialog
        else {
            ui.heading("Profile storage");
            let folder = self.folder.display().to_string();
            ui.add(egui::Label::new(&folder).wrap().selectable(true));
            return ui
                .horizontal(|ui| {
                    if ui.button("Open folder").clicked()
                        && let Err(e) = fsops::open_external(&self.folder)
                    {
                        self.fail(format!("Could not open profile folder: {e}"));
                        return true;
                    }
                    if ui.button("Copy path").clicked() {
                        ui.ctx().copy_text(folder);
                        self.message = "Profile folder path copied.".into();
                        self.error = false;
                        return true;
                    }
                    ui.button("Close").clicked()
                })
                .inner;
        };
        ui.heading(*title);
        ui.label("Name");
        ui.add(
            egui::TextEdit::singleline(name)
                .char_limit(90)
                .desired_width(f32::INFINITY),
        );
        ui.label("Description");
        ui.add(
            egui::TextEdit::singleline(description)
                .char_limit(350)
                .desired_width(f32::INFINITY),
        );
        if source.is_none() {
            ui.checkbox(&mut self.include_pc, "Include Live View settings");
        } else if let Some(s) = source {
            ui.small(format!("{} · FW {} · {}", s.product, s.firmware, s.created));
        }
        if !error.is_empty() {
            ui.colored_label(RED, error.as_str());
        }
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                return true;
            }
            let label = if overwrite.is_some() {
                "Save changes"
            } else {
                "Save profile"
            };
            if !ui
                .add_enabled(!name.trim().is_empty(), egui::Button::new(label))
                .clicked()
            {
                return false;
            }
            if let Some(s) = source {
                s.name = name.trim().into();
                s.description = description.clone();
                let result = if let Some(path) = overwrite {
                    s.save(path, true).map(|_| path.clone())
                } else {
                    s.store(&self.folder)
                };
                match result {
                    Ok(path) => {
                        self.select(Some(path), *s.clone());
                        self.page = Page::Profiles;
                        self.reload_library();
                    }
                    Err(e) => {
                        *error = e.to_string();
                        return false;
                    }
                }
            } else {
                self.start(
                    ui.ctx(),
                    Job::Capture(
                        name.trim().into(),
                        description.clone(),
                        self.include_pc,
                        None,
                    ),
                    local.clone(),
                );
            }
            if self.profiles.filter == Filter::Recovery {
                self.profiles.filter = Filter::Saved;
            }
            true
        })
        .inner
    }
}

fn profile_row(
    ui: &mut Ui,
    path: &Path,
    s: &Snapshot,
    current: Option<&Current>,
    active: bool,
    wide: bool,
) -> Option<Action> {
    let recovery = is_recovery(s);
    let time = chrono::DateTime::parse_from_rfc3339(&s.created)
        .ok()
        .map(|t| t.with_timezone(&chrono::Local));
    let date = time
        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| s.created.clone());
    let title = if recovery && let Some(t) = time {
        format!("Recovery · {}", t.format("%H:%M"))
    } else {
        s.name.clone()
    };
    let (status, color) = match current {
        Some(c) if c.snapshot.product != s.product => ("Different model", BLUE()),
        Some(c) if c.snapshot.firmware != s.firmware => ("Different firmware", BLUE()),
        Some(_) => ("Firmware matches", TEAL),
        None => ("", TEXT_SOFT()),
    };
    let mut action = None;
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if wide { 51. } else { 64. }),
        Sense::hover(),
    );
    if active {
        ui.painter().rect_filled(r, rad(5.), BLUE_SOFT());
    }
    let right = r.right() - 6.;
    let buttons = Rect::from_min_max(pos2(right - 136., r.top()), pos2(right, r.bottom()));
    place(
        ui,
        egui::UiBuilder::new()
            .max_rect(buttons)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            let menu = ui.button("…").on_hover_text(format!("Manage {title}"));
            egui::Popup::menu(&menu).show(|ui| {
                menu_style(ui, 195.);
                let mut item = |ui: &mut Ui, g, label, a, danger| {
                    if menubar::context_item(ui, g, label, "", true, danger).clicked() {
                        action = Some(a);
                        ui.close();
                    }
                };
                item(
                    ui,
                    Glyph::Copy,
                    if recovery {
                        "Save as profile…"
                    } else {
                        "Duplicate"
                    },
                    Action::Copy,
                    false,
                );
                if !recovery {
                    item(ui, Glyph::Pencil, "Rename / edit", Action::Rename, false);
                }
                item(ui, Glyph::Download, "Export JSON…", Action::Export, false);
                ui.separator();
                item(ui, Glyph::Trash, "Delete…", Action::Delete, true);
            });
            if ui.button("Compare").clicked() {
                action = Some(Action::Compare);
            }
        },
    );
    let x = right - 306.;
    if wide {
        let p = ui.painter();
        p.text(
            pos2(x, r.top() + 7.),
            egui::Align2::LEFT_TOP,
            &date,
            regular(13.),
            TEXT(),
        );
        p.text(
            pos2(x, r.top() + 27.),
            egui::Align2::LEFT_TOP,
            status,
            regular(12.),
            color,
        );
    }
    icons::glyph(
        ui.painter(),
        Rect::from_center_size(pos2(r.left() + 16., r.center().y), vec2(17., 17.)),
        if recovery {
            Glyph::Refresh
        } else {
            Glyph::Bookmark
        },
        BLUE(),
    );
    let text = Rect::from_min_max(
        r.min + vec2(33., 5.),
        pos2(if wide { x - 10. } else { buttons.left() - 5. }, r.bottom()),
    );
    place(
        ui,
        egui::UiBuilder::new()
            .max_rect(text)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            let response = ui
                .add(
                    egui::Label::new(RichText::new(title).font(semibold(14.)))
                        .truncate()
                        .sense(Sense::click()),
                )
                .on_hover_text(format!(
                    "{}\n{}\n{} · FW {} · {}\n{}\n{}\nDouble-click to compare",
                    s.name,
                    s.description,
                    s.product,
                    s.firmware,
                    status,
                    s.created,
                    path.display()
                ));
            if response.double_clicked() {
                action = Some(Action::Compare);
            }
            if !wide {
                ui.add(
                    egui::Label::new(RichText::new(&date).small().color(TEXT_SOFT())).truncate(),
                );
            }
            let subtitle = if !wide && !status.is_empty() && status != "Firmware matches" {
                status
            } else if s.description.is_empty() {
                &s.product
            } else {
                &s.description
            };
            ui.add(
                egui::Label::new(
                    RichText::new(subtitle)
                        .small()
                        .color(if subtitle == status {
                            color
                        } else {
                            TEXT_SOFT()
                        }),
                )
                .truncate(),
            )
            .on_hover_text(subtitle);
        },
    );
    action
}
