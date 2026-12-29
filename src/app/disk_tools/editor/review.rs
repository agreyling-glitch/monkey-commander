use super::*;

struct Change {
    glyph: Glyph,
    title: String,
    detail: String,
    tag: String,
}
fn changes(before: &Version, after: &Version) -> Vec<Change> {
    let mut rows = Vec::new();
    let mut order = before
        .rows
        .iter()
        .filter(|r| after.index(r.slot).is_some())
        .map(|e| e.slot);
    if after.rows.iter().any(|e| order.next() != Some(e.slot)) {
        rows.push(Change {
            glyph: Glyph::Columns,
            title: "Reorder directory".into(),
            detail: after
                .rows
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>()
                .join(" · "),
            tag: format!("First · {}", after.first()),
        });
    }
    if before.label != after.label || before.id != after.id {
        rows.push(Change {
            glyph: Glyph::Drive,
            title: "Disk label and ID".into(),
            detail: format!(
                "{} / {} → {} / {}",
                before.label, before.id, after.label, after.id
            ),
            tag: "Header".into(),
        });
    }
    for old in &before.rows {
        if let Some(i) = after.index(old.slot) {
            if old.name != after.rows[i].name {
                rows.push(Change {
                    glyph: Glyph::Pencil,
                    title: format!("Rename {}", old.name),
                    detail: format!("New name · {}", after.rows[i].name),
                    tag: old.kind.into(),
                });
            }
        } else {
            rows.push(Change {
                glyph: Glyph::Trash,
                title: format!("Scratch {}", old.name),
                detail: format!("{} · Removed from this copy only", old.kind),
                tag: format!("+{}", layout::count(old.blocks as usize, "block")),
            });
        }
    }
    rows
}
impl Editor {
    pub(in crate::app::disk_tools) fn poll(
        &mut self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
    ) {
        if let Some(job) = &mut self.job {
            job.poll(ctx);
            if let Some(result) = job.result.take() {
                self.job = None;
                if result.is_ok() {
                    self.saved = true;
                    app.reload_dirs(std::slice::from_ref(&self.folder));
                }
                self.result = Some(result);
            }
        }
    }
    pub(super) fn review_source(&mut self) {
        self.result = None;
        self.source_error = self.draft.recheck().err();
    }
    fn save(&mut self) {
        let draft = self.draft.clone();
        let folder = self.folder.clone();
        let name = self.filename.clone();
        self.step.store(0, Ordering::Release);
        let step = self.step.clone();
        self.job = Some(Worker::start(move |stop| {
            draft.save(&folder, &name, stop, |i| step.store(i, Ordering::Release))
        }));
    }
    fn verification(&mut self, ui: &mut Ui) -> bool {
        let success = matches!(self.result, Some(Ok(_)));
        let failed = matches!(self.result, Some(Err(_)));
        let stage = if success {
            disk::STEPS.len()
        } else {
            self.step.load(Ordering::Acquire)
        };
        let title = if success {
            "Verification passed"
        } else if self
            .result
            .as_ref()
            .is_some_and(|r| matches!(r,Err(msg) if msg.starts_with("Cancelled")))
        {
            "Cancelled"
        } else if failed && stage >= 2 {
            "Verification failed"
        } else if failed {
            "Copy not saved"
        } else {
            "Verifying…"
        };
        layout::heading(
            ui,
            if failed { Glyph::Info } else { Glyph::Check },
            title,
            if success {
                "New PC file only · Original unchanged"
            } else {
                "No new image published"
            },
        );
        short(ui, &self.folder.join(&self.filename).display().to_string());
        layout::list().show(ui, |ui| {
            for (i, &name) in disk::STEPS.iter().enumerate() {
                layout::item(ui, false, |ui| {
                    let (g, c, status) = if i < stage {
                        (Glyph::Check, TEAL, "Passed")
                    } else if i == stage && failed {
                        (Glyph::Close, RED, "Stopped")
                    } else if i == stage {
                        (Glyph::Refresh, ORANGE, "Checking")
                    } else {
                        (Glyph::Info, TEXT_SOFT(), "Waiting")
                    };
                    icon(ui, g, c);
                    ui.label(name);
                    layout::state(ui, g, c, status);
                });
            }
        });
        let mut back = false;
        if let Some(job) = &self.job {
            ui.add(egui::ProgressBar::new(stage as f32 / 4.).animate(true));
            if action(
                ui,
                Glyph::Close,
                "Cancel",
                Secondary,
                job.cancelling()
                    .then_some("Cancellation requested. Waiting for the current check."),
            ) {
                job.cancel()
            }
        } else if let Some(Err(e)) = &self.result {
            layout::notice(
                ui,
                Glyph::Info,
                YELLOW,
                &format!("{e} Your draft is still available."),
            );
            if link(ui, Glyph::ArrowLeft, "Back to review") {
                self.result = None;
                self.review_source();
            }
        } else {
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "The new image matches the reviewed draft. The original stays unchanged.",
            );
            bar(ui, |ui| {
                back = action(ui, Glyph::ArrowLeft, "Back to editor", Main, None)
            });
            if back {
                self.result = None;
                self.filename = copy_name(self.draft.path(), &self.folder);
            }
        }
        back
    }
    pub(super) fn review(&mut self, ui: &mut Ui) -> bool {
        if self.job.is_some() || self.result.is_some() {
            return egui::ScrollArea::vertical()
                .id_salt("copy-outcome")
                .auto_shrink([false, false])
                .show(ui, |ui| self.verification(ui))
                .inner;
        }
        // Keep the decisions visible even in a small window, with a validation
        // warning or the full list of verification steps expanded.
        ui.spacing_mut().item_spacing.y = 4.;
        let error = egui::ScrollArea::vertical()
            .id_salt("review-fields")
            .max_height((ui.available_height() - 56.).max(80.))
            .auto_shrink([false, false])
            .show(ui, |ui| self.review_fields(ui))
            .inner;
        let mut back = false;
        bar(ui, |ui| {
            if action(
                ui,
                Glyph::Download,
                "Save as & verify",
                Main,
                error.as_deref(),
            ) {
                self.save();
                ui.ctx().request_repaint();
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                back = link(ui, Glyph::ArrowLeft, "Back to editor");
            });
        });
        back
    }
    fn review_fields(&mut self, ui: &mut Ui) -> Option<String> {
        let before = self.draft.original();
        let after = self.draft.current();
        let rows = changes(before, after);
        let name = self
            .draft
            .path()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        layout::heading(
            ui,
            Glyph::Check,
            "Review changes",
            &format!("{name} · Original kept"),
        );
        ui.horizontal(|ui| {
            ui.label(RichText::new(layout::count(rows.len(), "change")).font(semibold(14.)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.small(format!(
                    "Free blocks · {} → {}   ·   {} / 144 slots",
                    before.free(),
                    after.free(),
                    after.rows.len()
                ));
            });
        });
        if rows.is_empty() {
            layout::notice(ui, Glyph::Info, chrome::SYSTEM_BLUE, NO_CHANGES);
        } else {
            layout::list().inner_margin(7).show(ui, |ui| {
                let start = ui.cursor().min;
                let width = ui.available_width();
                icons::glyph(
                    ui.painter(),
                    Rect::from_center_size(start + vec2(width / 2. - 20., 16.), vec2(15., 15.)),
                    Glyph::ArrowRight,
                    BLUE(),
                );
                ui.columns(2, |cols| {
                    for (i, title, first) in [
                        (0, "Original · First entry", before.first()),
                        (1, "Copy · First entry", after.first()),
                    ] {
                        let ui = &mut cols[i];
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.small(title);
                        ui.label(RichText::new(first).font(semibold(13.)).color(if i == 0 {
                            TEXT()
                        } else {
                            TEAL
                        }));
                    }
                });
            });
            layout::list().show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("copy-changes")
                    .max_height(211.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        for row in &rows {
                            layout::item(ui, false, |ui| {
                                let warning = row.glyph == Glyph::Trash;
                                icon(
                                    ui,
                                    row.glyph,
                                    if warning { YELLOW } else { chrome::SYSTEM_BLUE },
                                );
                                layout::lines(
                                    ui,
                                    &row.title,
                                    &row.detail,
                                    &row.title,
                                    (ui.available_width() * 0.36).min(202.),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&row.tag).size(12.).color(if warning {
                                                YELLOW
                                            } else {
                                                TEXT_SOFT()
                                            }),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&row.tag);
                                });
                            });
                        }
                    });
            });
            if rows.iter().any(|c| c.glyph != Glyph::Drive) {
                layout::notice(
                    ui,
                    Glyph::Info,
                    YELLOW,
                    "Programs may depend on the original filenames and load order. Structural checks cannot test gameplay.",
                );
            }
            let mut browse = None;
            ui.columns(2, |cols| {
                if let Err(e) =
                    backup::local_folder(&mut cols[0], &mut self.folder, "Save new image in")
                {
                    browse = Some(e);
                }
                cols[1].label(RichText::new("Save as").font(semibold(13.)));
                cols[1].add(
                    egui::TextEdit::singleline(&mut self.filename).desired_width(f32::INFINITY),
                );
            });
            if let Some(error) = browse {
                ui.colored_label(YELLOW, error);
            }
        }
        let error = self
            .source_error
            .clone()
            .or_else(|| self.draft.destination(&self.folder, &self.filename).err());
        if !rows.is_empty() {
            if let Some(reason) = &error {
                layout::notice(ui, Glyph::Info, YELLOW, reason);
                if self.source_error.is_none() && !reason.starts_with("Safe Mode") {
                    let suggestion = copy_name(self.draft.path(), &self.folder);
                    if suggestion != self.filename
                        && link(ui, Glyph::Pencil, &format!("Use “{suggestion}”"))
                    {
                        self.filename = suggestion;
                    }
                }
            }
            if link(
                ui,
                if self.checks {
                    Glyph::ChevronDown
                } else {
                    Glyph::ChevronRight
                },
                "Verification · Required",
            ) {
                self.checks = !self.checks
            }
            if self.checks {
                for step in disk::STEPS {
                    ui.horizontal(|ui| {
                        icon(ui, Glyph::Check, TEAL);
                        ui.small(step);
                    });
                }
            }
        }
        error
    }
}
