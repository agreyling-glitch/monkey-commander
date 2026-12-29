use super::*;
use backup::{actions, chunk, icon, layout, primary};

fn end(ui: &mut Ui, caption: &str, side: &End, color: Color32) {
    chunk().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.small(caption);
        ui.horizontal(|ui| {
            icon(
                ui,
                if matches!(side, End::Pc(_)) {
                    Glyph::Desktop
                } else {
                    Glyph::Drive
                },
                color,
            );
            ui.add(
                egui::Label::new(RichText::new(side.label()).font(semibold(13.)).color(color))
                    .truncate(),
            )
            .on_hover_text(side.label());
        });
        ui.horizontal(|ui| {
            icon(ui, Glyph::Folder, YELLOW);
            ui.add(egui::Label::new(side.folder()).truncate())
                .on_hover_text(side.folder());
        });
    });
}

fn status(s: Status) -> (&'static str, Color32) {
    match s {
        Status::New => ("New", Color32::from_rgb(87, 168, 255)),
        Status::Different => ("Different", ORANGE),
        Status::Tentative => ("Same size & time", YELLOW),
        Status::TargetOnly => ("Target only", TEAL),
        Status::Identical => ("Identical", GREEN),
    }
}

fn row(ui: &mut Ui, r: &engine::Row, on: &mut bool, review: bool) {
    let (state, color) = status(r.status);
    let source = if r.status == Status::TargetOnly {
        &r.target
    } else {
        &r.source
    };
    let detail = if source != &r.target {
        format!("{} → {}", format_size(r.bytes), r.target)
    } else if r.status == Status::TargetOnly {
        format!("{} · Kept at destination", format_size(r.bytes))
    } else {
        format_size(r.bytes)
    };
    layout::item(ui, *on, |ui| {
        if !review {
            layout::check(
                ui,
                on,
                false,
                matches!(r.status, Status::New | Status::Different),
            )
            .on_hover_text(source);
        }
        let g = match r.status {
            Status::New => Glyph::Plus,
            Status::Different => Glyph::Columns,
            Status::Tentative => Glyph::Question,
            Status::TargetOnly => Glyph::Check,
            Status::Identical => Glyph::Check,
        };
        icon(
            ui,
            layout::file_icon(source),
            identity::ink(Color32::from_rgb(108, 171, 241)),
        );
        layout::lines(ui, source, &detail, source, 157.);
        let label = if review && r.status == Status::Different {
            "Replace"
        } else {
            state
        };
        layout::state(ui, g, color, label);
    });
}

impl Dialog {
    fn side(&mut self, ui: &mut Ui, app: &MonkeyCommanderApp) {
        let controls = !self.editing && self.ready.is_none();
        if controls {
            ui.label(RichText::new("Saved copy").font(semibold(13.)));
            let mut next = None;
            egui::ComboBox::from_id_salt("repeat-pair")
                .width(ui.available_width())
                .truncate()
                .selected_text(&self.pair.name)
                .show_ui(ui, |ui| {
                    for (i, p) in self.book.iter().enumerate() {
                        if ui
                            .selectable_label(p.name == self.pair.name, &p.name)
                            .clicked()
                        {
                            next = Some(i);
                        }
                    }
                });
            if let Some(i) = next {
                self.choose(self.book[i].clone(), &app.ultimate_sessions);
            }
            let source = panes(app);
            if ui
                .add_enabled(source.is_ok(), egui::Button::new("New from panes…"))
                .on_disabled_hover_text(source.as_ref().err().cloned().unwrap_or_default())
                .on_hover_text("Active folder → opposite folder")
                .clicked()
                && let Ok(p) = source
            {
                *self = Self::new(std::mem::take(&mut self.book), p, false);
            }
        }
        end(ui, "FROM", &self.pair.from, TEAL);
        end(ui, "TO", &self.pair.to, YELLOW);
        if (controls || self.editing) && self.names.is_empty() {
            ui.small("EXCLUSIONS");
            let tmp =
                layout::option(ui, &mut self.pair.skip_tmp, "Temporary files (*.tmp)").changed();
            let txt = layout::option(ui, &mut self.pair.skip_txt, "Text files (*.txt)").changed();
            if !self.editing && (tmp || txt) {
                self.compare(&app.ultimate_sessions, false);
            }
            if self.saved.as_ref().is_some_and(|s| {
                s.skip_tmp != self.pair.skip_tmp || s.skip_txt != self.pair.skip_txt
            }) && !self.editing
            {
                ui.small("This run only. Use Edit saved copy to keep these exclusions.");
            }
        }
        ui.separator();
        ui.small("One way · Run on demand. No passwords, scheduled jobs or mirror deletions.");
    }

    fn edit(&mut self, ui: &mut Ui, app: &MonkeyCommanderApp) -> bool {
        ui.label("Name");
        ui.add(
            egui::TextEdit::singleline(&mut self.pair.name)
                .char_limit(42)
                .desired_width(ui.available_width()),
        );
        ui.label("Folder pair");
        chunk().show(ui, |ui| {
            for e in [&self.pair.from, &self.pair.to] {
                ui.label(format!("{} · {}", e.label(), e.folder()));
            }
        });
        ui.label("Each run starts with a new comparison. Sign-in details and replacement approvals are never saved.");
        if !self.pair.names.is_empty() {
            ui.collapsing(
                format!("{} destination name changes", self.pair.names.len()),
                |ui| {
                    for (old, new) in &self.pair.names {
                        ui.label(format!("{old} → {new}"));
                    }
                },
            );
        }
        if let Some(e) = &self.error {
            ui.colored_label(YELLOW, e);
        }
        let mut keep = true;
        actions(ui, |ui| {
            if ui.button("Cancel").clicked() {
                if let Some(p) = self.saved.clone().or_else(|| self.book.first().cloned()) {
                    self.choose(p, &app.ultimate_sessions);
                } else {
                    keep = false;
                }
                return;
            }
            if self.remove {
                if ui.button("Remove saved copy only").clicked() {
                    match self.persist(None) {
                        Err(e) => self.error = Some(e),
                        Ok(()) => {
                            if let Some(p) = self.book.first().cloned() {
                                self.choose(p, &app.ultimate_sessions);
                            } else {
                                keep = false;
                            }
                        }
                    }
                }
            } else {
                if self.saved.is_some() && small_btn(ui, "Remove…", ORANGE).clicked() {
                    self.remove = true;
                }
                if primary(
                    ui,
                    if self.saved.is_some() {
                        "Save changes"
                    } else {
                        "Save & compare"
                    },
                    !self.pair.name.trim().is_empty(),
                ) {
                    self.pair.name = self.pair.name.trim().to_owned();
                    let mut next = self.pair.clone();
                    if !self.remember
                        && let Some(s) = &self.saved
                    {
                        next.names = s.names.clone();
                        next.approved = s.approved.clone();
                    }
                    match self.persist(Some(next.clone())) {
                        Ok(()) => self.choose(next, &app.ultimate_sessions),
                        Err(e) => self.error = Some(e),
                    }
                }
            }
        });
        if self.remove {
            ui.colored_label(
                YELLOW,
                "Remove this saved comparison? Both folders and their files will be kept.",
            );
        }
        keep
    }

    fn review_names(&mut self, ui: &mut Ui, app: &MonkeyCommanderApp, max: f32) {
        ui.label("Choose a destination name for each item. The source stays unchanged.");
        let mut valid = true;
        let mut used = HashSet::new();
        egui::ScrollArea::vertical()
            .id_salt("name-list")
            .max_height(max)
            .show(ui, |ui| {
                for item in &mut self.names {
                    ui.push_id(ui.make_persistent_id(&item.issue.source), |ui| {
                        chunk().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.small(if item.issue.folder {
                                "SOURCE FOLDER"
                            } else {
                                "SOURCE FILE"
                            });
                            ui.strong(&item.issue.source);
                            ui.colored_label(YELLOW, &item.issue.reason);
                            ui.label(format!("Copy as on {}", self.pair.to.label()));
                            ui.add(
                                egui::TextEdit::singleline(&mut item.value)
                                    .desired_width(ui.available_width()),
                            );
                            if let Err(e) = item.check(&self.pair, &self.taken, &mut used) {
                                valid = false;
                                ui.colored_label(YELLOW, e);
                            }
                            if small_btn(ui, "Use suggestion", BLUE()).clicked() {
                                item.value = item.issue.suggested.clone();
                            }
                        });
                    });
                }
            });
        layout::option(
            ui,
            &mut self.remember,
            "Remember these names for this folder pair",
        );
        actions(ui, |ui| {
            if ui.button("Back").clicked() {
                if let Some(p) = self.saved.clone() {
                    self.clear();
                    self.pair = p;
                    self.remember = true;
                    self.editing = true;
                }
                return;
            }
            if primary(ui, "Use names & compare", valid) {
                for n in &self.names {
                    self.pair.change(&n.issue.source, &n.value);
                }
                self.compare(&app.ultimate_sessions, self.hashes);
            }
        });
    }

    fn review_saved_names(&mut self, ui: &mut Ui) {
        if self.pair.names.is_empty() {
            return;
        }
        ui.collapsing(
            format!("Approved destination names ({})", self.pair.names.len()),
            |ui| {
                if small_btn(ui, "Review mappings…", BLUE()).clicked() {
                    let Some(plan) = self.plan.as_ref() else {
                        return;
                    };
                    self.taken = reserved(plan);
                    self.names = self
                        .pair
                        .names
                        .iter()
                        .map(|(src, to)| Name {
                            issue: engine::Issue {
                                source: src.clone(),
                                reason: format!("Current destination name · {to}"),
                                suggested: filenames::suggestion(
                                    src.rsplit('/').next().unwrap_or_default(),
                                )
                                .unwrap_or_else(|| to.clone()),
                                folder: plan.source_folder(src),
                            },
                            value: to.clone(),
                            existing: true,
                        })
                        .collect();
                    self.plan = None;
                    self.selected.clear();
                }
                for (src, to) in &self.pair.names {
                    ui.label(format!("{src} → {to}"));
                }
            },
        );
    }

    fn comparison(
        &mut self,
        ui: &mut Ui,
        app: &mut MonkeyCommanderApp,
        max: f32,
        submit: &mut Option<(bool, usize)>,
    ) -> bool {
        let review = self.ready.is_some();
        if !review {
            let mut rescan = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Folder comparison").font(semibold(14.)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if small_btn(ui, "Refresh", BLUE()).clicked() {
                        rescan = Some(false);
                    }
                    if small_btn(
                        ui,
                        if self.hashes {
                            "Recheck hashes"
                        } else {
                            "Check hashes"
                        },
                        BLUE(),
                    )
                    .clicked()
                    {
                        rescan = Some(true);
                    }
                });
            });
            if let Some(hashes) = rescan {
                self.compare(&app.ultimate_sessions, hashes);
                return true;
            }
            self.review_saved_names(ui);
        }
        let Some(plan) = &self.plan else {
            return true;
        };
        let selected = self.selected_indices();
        let count = if review {
            selected.len()
        } else {
            plan.rows.len()
        };
        if count == 0 {
            ui.small("No files in these folders match the current filters.");
        } else {
            layout::list().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.;
                egui::ScrollArea::vertical()
                    .id_salt(("comparison", review))
                    .max_height(max)
                    .auto_shrink([false, true])
                    .show_rows(ui, 50., count, |ui, range| {
                        for n in range {
                            let i = if review { selected[n] } else { n };
                            ui.push_id(i, |ui| {
                                row(ui, &plan.rows[i], &mut self.selected[i], review)
                            });
                        }
                    });
            });
        }
        if !review && small_btn(ui, "New only", BLUE()).clicked() {
            self.selected = new_only(&plan.rows);
        }
        let mut replacements = 0;
        let mut bytes = 0u64;
        let mut count = 0;
        for (&on, r) in self.selected.iter().zip(&plan.rows) {
            if on {
                count += 1;
                bytes = bytes.saturating_add(r.bytes);
                replacements += usize::from(r.status == Status::Different);
            }
        }
        ui.label(format!(
            "{count} selected · {} · {} · {} excluded",
            format_size(bytes),
            layout::count(replacements, "replacement"),
            plan.excluded
        ));
        if review {
            if replacements > 0 {
                layout::option(
                    ui,
                    &mut self.replace,
                    &format!(
                        "Replace {} on {}",
                        layout::count(replacements, "selected file"),
                        self.pair.to.label()
                    ),
                );
            }
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "Only the selected files will be copied and verified. Target-only files will be kept.",
            );
        } else if self.hashes {
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "Hashes checked. Matching content and target-only files are kept.",
            );
        } else {
            layout::notice(
                ui,
                Glyph::Info,
                BLUE(),
                "A matching size and time are tentative. Check hashes before treating files as identical. Target-only files are always kept.",
            );
        }
        let allowed = self.permission();
        if let Err(e) = &allowed {
            ui.colored_label(YELLOW, e);
        }
        *submit = Some((allowed.is_ok() && count != 0, replacements));
        true
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        app: &mut MonkeyCommanderApp,
        max: f32,
        submit: &mut Option<(bool, usize)>,
    ) -> bool {
        if self.editing {
            return self.edit(ui, app);
        }
        if self.ready.is_none() && self.names.is_empty() {
            let mut edit = false;
            ui.horizontal_wrapped(|ui| {
                if self.endpoints.is_some() {
                    let both = matches!(self.pair.from, End::Ultimate { .. })
                        && matches!(self.pair.to, End::Ultimate { .. });
                    icon(ui, Glyph::Check, TEAL);
                    ui.colored_label(
                        TEAL,
                        if both {
                            "Both device IDs verified"
                        } else {
                            "Device ID verified"
                        },
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    edit = small_btn(ui, "Edit saved copy…", BLUE()).clicked();
                });
            });
            if edit {
                self.clear();
                self.editing = true;
                return true;
            }
        }
        if self.work.is_some() {
            let phase = if self.plan.is_some() {
                "Reviewing selected files"
            } else if self.hashes {
                "Checking hashes"
            } else {
                "Comparing folders"
            };
            let mut activity = xfer::backup::Activity {
                phase,
                ..Default::default()
            };
            {
                let current = self.activity.lock().unwrap();
                activity.files_done = current.count;
                activity.path.clone_from(&current.path);
            }
            backup::progress(ui, &activity);
            return true;
        }
        if let Some(e) = &self.error {
            ui.colored_label(YELLOW, e);
            let folder = self.activity.lock().unwrap().problem.clone();
            if let Some(folder) = folder
                && ui.button("Show in folder").clicked()
            {
                app.show_in_folder(folder, None);
                return false;
            }
            if ui.button("Compare again").clicked() {
                self.compare(&app.ultimate_sessions, self.hashes);
            }
            return true;
        }
        if !self.names.is_empty() {
            self.review_names(ui, app, max);
            return true;
        }
        self.comparison(ui, app, max, submit)
    }

    pub(in crate::app) fn show(
        &mut self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
        esc: bool,
    ) -> bool {
        if esc {
            return false;
        }
        self.poll(ctx, &app.ultimate_sessions);
        let width = (ctx.content_rect().width() - 68.).clamp(340., 958.);
        let height = (ctx.content_rect().height() - 178.).clamp(160., 625.);
        let mut keep = true;
        dialog(ctx, "repeat-copy", width, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 8.;
            let title = if self.editing {
                if self.saved.is_none() {
                    "Save as repeat copy"
                } else {
                    "Edit saved copy"
                }
            } else if !self.names.is_empty() {
                "Review destination names"
            } else if self.ready.is_some() {
                "Review copy"
            } else {
                "Repeat copy"
            };
            let sub = format!(
                "{} · {} → {}",
                self.pair.name,
                self.pair.from.label(),
                self.pair.to.label()
            );
            let locked = self
                .endpoints
                .as_ref()
                .and_then(|e| e[1].target.as_ref())
                .is_some_and(|t| t.client.protected());
            layout::trail(
                ui,
                Glyph::Clipboard,
                &["Operations Queue", "Repeat copy"],
                Some(locked),
            );
            let mut submit = None;
            layout::columns(ui, "repeat-layout", height, |ui, rail| {
                if rail {
                    self.side(ui, app);
                } else {
                    layout::heading(ui, Glyph::Columns, title, &sub);
                    keep = self.body(ui, app, (height - 280.).clamp(125., 326.), &mut submit);
                }
            });
            layout::footer(ui, "One way · SHA-256 required", |ui| {
                if let Some((enabled, replacements)) = submit {
                    if self.ready.is_some() {
                        if primary(
                            ui,
                            "Copy & verify",
                            enabled && (replacements == 0 || self.replace),
                        ) {
                            match self.enqueue(app) {
                                Ok(()) => keep = false,
                                Err(e) => self.error = Some(e),
                            }
                        }
                        if ui.button("Back").clicked() {
                            self.ready = None;
                            self.replace = false;
                        }
                    } else if primary(ui, "F5 · Review copy", enabled)
                        || enabled && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5))
                    {
                        self.prepare();
                    }
                }
                if ui
                    .button(if self.work.is_some() {
                        "Stop & close"
                    } else {
                        "Close"
                    })
                    .clicked()
                {
                    keep = false;
                }
            });
        });
        keep
    }
}
