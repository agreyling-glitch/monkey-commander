use super::*;
use monkey_commander_domain::petscii::petscii_char;

fn bytes(n: u64) -> String {
    let mut s = n.to_string();
    for i in (1..s.len()).rev().skip(2).step_by(3) {
        s.insert(i, ',')
    }
    format!("{s} B")
}
fn glyph(kind: &str) -> Glyph {
    if kind == "PRG" {
        Glyph::Resume
    } else {
        Glyph::Document
    }
}
fn message(ui: &mut Ui, reason: &str) {
    layout::notice(ui, Glyph::Info, YELLOW, reason)
}
fn bottom_actions(ui: &mut Ui, buttons: impl FnOnce(&mut Ui)) {
    ui.add_space((ui.available_height() - 58.).max(0.));
    layout::footer(ui, "", buttons)
}
// Keep the identifying folder or filename visible on long PC paths.
fn path_label(ui: &mut Ui, path: &str, width: f32) {
    let font = regular(12.5);
    let text = elide_left(ui.painter(), path, &font, width - 4.);
    ui.allocate_ui_with_layout(
        vec2(width, 22.),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add(egui::Label::new(RichText::new(text).font(font)).truncate())
                .on_hover_text(path);
        },
    );
}
fn section(ui: &mut Ui, g: Glyph, name: &str, right: &str, active: bool) {
    let ink = if active { BLUE() } else { TEXT_SOFT() };
    egui::Frame::new()
        .fill(if active { BLUE_SOFT() } else { TRACK() })
        .inner_margin(9)
        .corner_radius(rad(5.))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                icon(ui, g, ink);
                let width = (ui.available_width() - 95.).max(60.);
                ui.allocate_ui_with_layout(
                    vec2(width, 19.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(name).font(semibold(13.))).truncate(),
                        )
                        .on_hover_text(name);
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    media::sub(ui, right)
                });
            });
        });
}
impl Browser {
    fn name(&self) -> String {
        self.source
            .path()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    pub(super) fn source_pane(&mut self, ui: &mut Ui) {
        section(ui, Glyph::Archive, &self.name(), "Read only", true);
        ui.horizontal(|ui| {
            icon(ui, Glyph::Folder, YELLOW);
            let path = self.source.path().display().to_string();
            path_label(ui, &path, ui.available_width());
        });
        let count = self.marks.iter().filter(|&&m| m).count();
        let all = count == self.marks.len();
        let mut mark = all;
        ui.horizontal(|ui| {
            ui.add_space(6.);
            if layout::check(ui, &mut mark, !all && count > 0, true)
                .on_hover_text("Mark or unmark all files")
                .changed()
            {
                self.marks.fill(mark)
            }
            media::sub(ui, "Name");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                media::sub(ui, "Size");
                ui.add_space(71.);
                media::sub(ui, "Type")
            });
        });
        layout::list().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.;
            egui::ScrollArea::vertical()
                .max_height(234.)
                .show(ui, |ui| {
                    for (i, entry) in self.source.entries().iter().enumerate() {
                        let current = i == self.focus;
                        let marked = self.marks[i];
                        let color = if current { BLUE() } else { TEXT() };
                        let fill = if current {
                            mix(BLUE(), INPUT_BG(), 0.71)
                        } else if marked {
                            mix(BLUE(), INPUT_BG(), 0.89)
                        } else {
                            Color32::TRANSPARENT
                        };
                        egui::Frame::new()
                            .fill(fill)
                            .inner_margin(5)
                            .corner_radius(rad(5.))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    layout::check(ui, &mut self.marks[i], false, true)
                                        .on_hover_text(format!("Mark {}", entry.name));
                                    let (r, res) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 23.),
                                        Sense::click(),
                                    );
                                    res.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::Role::Button,
                                            true,
                                            current,
                                            entry.name.as_str(),
                                        )
                                    });
                                    let p = ui.painter_at(r);
                                    if res.hovered() || res.has_focus() {
                                        p.rect_stroke(
                                            r,
                                            rad(3.),
                                            Stroke::new(1., BLUE()),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    let left = r.left();
                                    let y = r.center().y;
                                    icons::glyph(
                                        &p,
                                        Rect::from_center_size(pos2(left + 9., y), vec2(14., 14.)),
                                        glyph(entry.kind),
                                        color,
                                    );
                                    let name = elide_right(
                                        &p,
                                        &entry.name,
                                        &regular(13.),
                                        (r.width() - 158.).max(20.),
                                    );
                                    p.text(
                                        pos2(left + 24., y),
                                        Align2::LEFT_CENTER,
                                        name,
                                        regular(13.),
                                        color,
                                    );
                                    p.text(
                                        pos2(r.right() - 104., y),
                                        Align2::CENTER_CENTER,
                                        entry.kind,
                                        regular(11.5),
                                        TEXT_SOFT(),
                                    );
                                    p.text(
                                        r.right_center(),
                                        Align2::RIGHT_CENTER,
                                        bytes(entry.size() as u64),
                                        regular(12.),
                                        TEXT(),
                                    );
                                    if current
                                        && ui.input(|i| {
                                            i.key_pressed(Key::ArrowUp)
                                                || i.key_pressed(Key::ArrowDown)
                                        })
                                    {
                                        res.scroll_to_me(None)
                                    }
                                    if res.clicked() {
                                        self.focus = i;
                                        self.hex = false;
                                    }
                                    if res.double_clicked() && self.source.issue().is_none() {
                                        self.focus = i;
                                        self.hex = false;
                                        self.page = Page::Preview
                                    }
                                    res.on_hover_text(&entry.name);
                                });
                            });
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            let ids = self.selected();
            let total = ids
                .iter()
                .map(|&i| self.source.entries()[i].size() as u64)
                .sum();
            let label = if self.marks.contains(&true) {
                "Marked"
            } else {
                "Current"
            };
            ui.label(
                RichText::new(format!(
                    "{label} · {} of {} · {}",
                    ids.len(),
                    self.marks.len(),
                    bytes(total)
                ))
                .size(12.)
                .color(BLUE()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .link(if all { "Unmark all" } else { "Mark all" })
                    .clicked()
                {
                    self.marks.fill(!all)
                }
            });
        });
        if let Some(reason) = self.lock() {
            message(ui, reason)
        }
    }
    fn destination(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            icon(ui, Glyph::Folder, YELLOW);
            let text = if self.dest.as_os_str().is_empty() {
                "Choose a folder…".to_owned()
            } else {
                self.dest.display().to_string()
            };
            let w = (ui.available_width() - 101.).max(70.);
            path_label(ui, &text, w);
            if ui.button("Browse…").clicked() {
                let start = if self.dest.as_os_str().is_empty() {
                    config::home()
                } else {
                    self.dest.clone()
                };
                match pick::explorer_folder(0, &start, "Destination on This PC", || true) {
                    Ok(Some(folder)) => {
                        if folder != self.dest {
                            self.result = Outcome::default();
                        }
                        self.dest = folder;
                        self.list_folder();
                        if self.page == Page::Review {
                            self.review()
                        }
                    }
                    Err(e) => self.folder_error = Some(e),
                    _ => {}
                }
            }
        });
    }
    pub(super) fn destination_pane(&mut self, ui: &mut Ui) {
        section(ui, Glyph::Folder, "Destination", "This PC", false);
        self.destination(ui);
        if self.dest.as_os_str().is_empty() {
            media::sub(
                ui,
                "Choose a local folder with Browse. The other pane is not a local destination.",
            );
            return;
        }
        ui.horizontal(|ui| {
            media::sub(ui, "Name");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                media::sub(ui, "Size")
            });
        });
        layout::list().inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .max_height(221.)
                .show(ui, |ui| {
                    if self.listings.is_empty() {
                        media::sub(ui, "No files to show.")
                    }
                    for (name, n) in self.listings.iter().take(250) {
                        let saved = self.result.saved.contains(name);
                        ui.horizontal(|ui| {
                            icon(
                                ui,
                                if saved {
                                    Glyph::Check
                                } else if n.is_some() {
                                    Glyph::Document
                                } else {
                                    Glyph::Folder
                                },
                                if saved { TEAL } else { TEXT_SOFT() },
                            );
                            ui.allocate_ui_with_layout(
                                vec2((ui.available_width() - 118.).max(52.), 23.),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(egui::Label::new(name).truncate())
                                        .on_hover_text(name);
                                },
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                media::sub(ui, n.map_or_else(|| "Folder".to_string(), bytes))
                            });
                        });
                    }
                });
        });
        ui.horizontal(|ui| {
            if sid_player::view::button(ui, Glyph::Refresh, "Refresh destination", None) {
                self.list_folder()
            }
            media::sub(
                ui,
                if self.listings.len() > 250 {
                    "First 250 items".into()
                } else {
                    layout::count(self.listings.len(), "item")
                },
            );
        });
    }
    pub(super) fn sidebar(&mut self, ui: &mut Ui) {
        media::caption(ui, "ARCHIVE CONTENTS");
        media::line(ui, Glyph::Archive, BLUE(), &self.name());
        ui.add_space(8.);
        for (i, e) in self.source.entries().iter().enumerate() {
            if media::item(
                ui,
                i == self.focus,
                glyph(e.kind),
                BLUE(),
                &format!("{}   ·   {}", e.name, e.kind),
                "",
            )
            .on_hover_text(&e.filename)
            .clicked()
            {
                self.focus = i;
                self.hex = false;
            }
        }
        media::bottom(ui);
        media::line(ui, Glyph::Check, TEAL, "Preview only · No execution");
    }
    pub(super) fn preview(&mut self, ui: &mut Ui) {
        let entry = &self.source.entries()[self.focus];
        let Some(data) = self.source.data(self.focus) else {
            return;
        };
        layout::heading(
            ui,
            glyph(entry.kind),
            &entry.name,
            &format!("{} · {}", entry.kind, bytes(data.len() as u64)),
        );
        ui.horizontal(|ui| {
            icon(ui, Glyph::Eye, TEXT_SOFT());
            media::sub(
                ui,
                if self.hex || entry.kind == "PRG" {
                    "Hex · First bytes"
                } else {
                    "PETSCII · First lines"
                },
            );
            if entry.kind == "SEQ" {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.selectable_value(&mut self.hex, true, "Hex");
                    ui.selectable_value(&mut self.hex, false, "Text");
                });
            }
        });
        let text = if entry.kind == "SEQ" && !self.hex {
            data.iter()
                .take(4096)
                .map(|&b| match b {
                    13 => '\n',
                    _ => petscii_char(b).unwrap_or('·'),
                })
                .collect::<String>()
        } else {
            use std::fmt::Write;
            let mut out = String::new();
            for (i, line) in data.chunks(8).take(128).enumerate() {
                let _ = write!(out, "{:04X}   ", i * 8);
                for byte in line {
                    let _ = write!(out, " {byte:02X}");
                }
                out.push('\n')
            }
            out
        };
        layout::list().inner_margin(13).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt(("sample", self.focus, self.hex))
                .max_height(137.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_height(128.);
                    ui.add(
                        egui::Label::new(RichText::new(text).font(mono(13.)))
                            .wrap()
                            .selectable(true),
                    );
                });
        });
        let pos = format!("{} of {}", self.focus + 1, self.marks.len());
        let mut fields = vec![
            ("Member", pos.as_str()),
            (
                "File type",
                if entry.kind == "PRG" {
                    "Program"
                } else {
                    "Sequential file"
                },
            ),
        ];
        let address;
        if entry.kind == "PRG" {
            address = format!("${:04X}", u16::from_le_bytes([data[0], data[1]]));
            fields.push(("Load address", &address))
        }
        fields.push(("PC filename", &entry.filename));
        media::fields(ui, &fields);
        bottom_actions(ui, |ui| {
            if action(ui, Glyph::Copy, "F5 · Copy…", Main, self.lock()) {
                self.review()
            }
            let mark = &mut self.marks[self.focus];
            if action(
                ui,
                if *mark { Glyph::Minus } else { Glyph::Plus },
                if *mark { "Unmark file" } else { "Mark file" },
                Secondary,
                None,
            ) {
                *mark ^= true
            }
            if action(ui, Glyph::ArrowLeft, "Back to archive", Secondary, None) {
                self.back();
            }
        });
    }
    pub(super) fn source_info(&self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 115.), Sense::hover());
        let p = ui.painter();
        let c = r.center();
        let disk = Rect::from_center_size(c, vec2(100., 94.));
        p.rect_filled(
            disk.translate(vec2(-11., -6.)),
            rad(5.),
            mix(YELLOW, INPUT_BG(), 0.72),
        );
        p.rect_filled(disk, rad(5.), TRACK());
        p.rect_stroke(
            disk,
            rad(5.),
            Stroke::new(1., TEXT_SOFT()),
            egui::StrokeKind::Inside,
        );
        let top = Rect::from_center_size(c - vec2(0., 26.), vec2(83., 27.));
        p.rect_filled(top, rad(2.), mix(YELLOW, TEXT(), 0.7));
        for j in 0..3 {
            p.hline(
                top.shrink(6.).x_range(),
                top.top() + 8. + j as f32 * 5.,
                Stroke::new(1., TRACK()),
            );
        }
        p.circle_filled(c + vec2(0., 9.), 14., INPUT_BG());
        p.circle_stroke(c + vec2(0., 9.), 13., Stroke::new(2., TEXT_SOFT()));
        p.circle_filled(c + vec2(0., 9.), 4., TEXT_SOFT());
        let tag = Rect::from_center_size(c - vec2(49., -22.), vec2(68., 31.));
        p.rect_filled(tag, rad(4.), BLUE());
        p.text(
            tag.center(),
            Align2::CENTER_CENTER,
            "LNX",
            semibold(15.),
            theme::on_accent(BLUE()),
        );
        media::caption(ui, "SOURCE ARCHIVE");
        media::line(ui, Glyph::Archive, BLUE(), &self.name());
        ui.horizontal(|ui| {
            icon(ui, Glyph::Folder, YELLOW);
            path_label(
                ui,
                &self
                    .source
                    .path()
                    .parent()
                    .unwrap_or(Path::new(""))
                    .display()
                    .to_string(),
                ui.available_width(),
            );
        });
        media::line(
            ui,
            Glyph::Document,
            TEXT_SOFT(),
            &format!("{} · PRG and SEQ", layout::count(self.marks.len(), "file")),
        );
        media::bottom(ui);
        media::line(ui, Glyph::Check, TEAL, "Archive stays unchanged");
    }
    pub(super) fn review_body(&mut self, ui: &mut Ui) {
        let total = self
            .plan
            .iter()
            .flat_map(|p| p.rows())
            .filter(|r| !r.skip)
            .map(|r| self.source.entries()[r.index].size() as u64)
            .sum();
        let count = self.plan.as_ref().map_or(0, |p| p.ready());
        layout::heading(
            ui,
            Glyph::Copy,
            "Copy from archive",
            &format!("{} · {}", layout::count(count, "file"), bytes(total)),
        );
        if ui.available_width() > 540. {
            ui.horizontal(|ui| {
                media::sub(ui, "Destination on This PC");
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    self.destination(ui)
                });
            });
        } else {
            media::sub(ui, "Destination on This PC");
            self.destination(ui);
        }
        if self
            .plan
            .as_ref()
            .is_some_and(|p| p.rows().iter().any(|r| r.conflict))
        {
            ui.horizontal(|ui| {
                media::sub(ui, "If a name exists");
                ui.add_space((ui.available_width() - 184.).max(0.));
                let old = self.skip;
                egui::ComboBox::from_id_salt("lnx-conflict")
                    .width(178.)
                    .selected_text(if self.skip {
                        "Skip existing"
                    } else {
                        "Keep both"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.skip, false, "Keep both");
                        ui.selectable_value(&mut self.skip, true, "Skip existing");
                    });
                if self.skip != old {
                    self.review()
                }
            });
        }
        self.rows(ui, false);
        let reason = self.lock().or(self.problem.as_deref()).or_else(|| {
            (self.plan.as_ref().is_none_or(|p| p.ready() == 0))
                .then_some("All files would be skipped. Choose Keep both or select other files.")
        });
        if let Some(e) = reason {
            message(ui, e)
        } else {
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "Verify each copy against the archive entry. Existing files stay unchanged.",
            )
        }
        let mut start = false;
        let mut back = false;
        bottom_actions(ui, |ui| {
            start = action(ui, Glyph::Copy, "Copy & verify", Main, reason);
            back = action(ui, Glyph::ArrowLeft, "Back to archive", Secondary, None);
        });
        if start {
            self.start(ui.ctx())
        } else if back {
            self.back();
        }
    }
    fn rows(&self, ui: &mut Ui, finished: bool) {
        let Some(plan) = &self.plan else { return };
        layout::list().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .max_height(if finished { 218. } else { 145. })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    for r in plan.rows() {
                        let entry = &self.source.entries()[r.index];
                        let (label, ink) = if r.skip {
                            (if finished { "Skipped" } else { "Skip" }, YELLOW)
                        } else if finished {
                            if self.result.saved.contains(&r.filename) {
                                ("Verified", TEAL)
                            } else {
                                ("Not saved", YELLOW)
                            }
                        } else if r.conflict {
                            ("Keep both", YELLOW)
                        } else {
                            ("New file", TEAL)
                        };
                        layout::item(ui, false, |ui| {
                            icon(ui, Glyph::Document, TEXT_SOFT());
                            ui.allocate_ui_with_layout(
                                vec2((ui.available_width() - 120.).max(72.), 38.),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&r.filename).font(semibold(13.)),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&r.filename);
                                    let detail = format!(
                                        "From {} · {}",
                                        entry.name,
                                        bytes(entry.size() as u64)
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&detail).size(11.5).color(TEXT_SOFT()),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(detail);
                                },
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(label).size(12.).color(ink));
                                icon(
                                    ui,
                                    if ink == TEAL {
                                        Glyph::Check
                                    } else {
                                        Glyph::Info
                                    },
                                    ink,
                                );
                            });
                        });
                    }
                });
        });
    }
    pub(super) fn progress(&self, ui: &mut Ui) {
        let Some(job) = &self.job else { return };
        let (done, name) = job.progress.lock().unwrap().clone();
        let n = self.plan.as_ref().unwrap().ready();
        layout::heading(
            ui,
            Glyph::Copy,
            "Copy & verify",
            &self.dest.display().to_string(),
        );
        media::fields(
            ui,
            &[
                ("Current file", &name),
                ("Verified", &format!("{done} of {n}")),
            ],
        );
        ui.add(egui::ProgressBar::new(done as f32 / n as f32).show_percentage());
        media::line(
            ui,
            Glyph::Info,
            TEXT_SOFT(),
            "Checking temporary copies before saving the files.",
        );
        bottom_actions(ui, |ui| {
            if action(
                ui,
                Glyph::Close,
                "Cancel",
                Secondary,
                job.stop
                    .load(Ordering::Acquire)
                    .then_some("Cancellation requested. Waiting for the current file."),
            ) {
                job.stop.store(true, Ordering::Release)
            }
        });
    }
    pub(super) fn results(&mut self, ui: &mut Ui) {
        let error = self.result.error.as_deref();
        layout::heading(
            ui,
            Glyph::Check,
            if error.is_some() {
                "Copy stopped"
            } else {
                "Copy complete"
            },
            &self.dest.display().to_string(),
        );
        if let Some(e) = error {
            message(ui, e)
        }
        let skipped = self
            .plan
            .iter()
            .flat_map(|p| p.rows())
            .filter(|r| r.skip)
            .count();
        media::line(
            ui,
            Glyph::Check,
            TEAL,
            &format!(
                "{} verified and saved · {skipped} skipped · 0 replaced",
                self.result.saved.len()
            ),
        );
        self.rows(ui, true);
        let mut reopen = false;
        let mut back = false;
        bottom_actions(ui, |ui| {
            if error.is_some() {
                reopen = action(ui, Glyph::Refresh, "Reopen archive", Main, None)
            }
            back = action(
                ui,
                Glyph::Columns,
                "Show in panes",
                if error.is_none() { Main } else { Secondary },
                None,
            );
        });
        if reopen {
            match Archive::open(self.source.path()) {
                Ok(a) => *self = Self::new(a, &self.dest),
                Err(e) => self.result.error = Some(e),
            }
        } else if back {
            self.back();
        }
    }
}
