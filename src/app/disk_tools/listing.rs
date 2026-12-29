use super::*;
use monkey_commander_infra::safety;
use std::fmt::Write;

pub(super) struct Export {
    pub folder: PathBuf,
    pub results: bool,
    name: String,
    pub(super) csv: bool,
    saved: Option<PathBuf>,
}
impl Default for Export {
    fn default() -> Self {
        Self {
            folder: PathBuf::new(),
            results: false,
            name: "Disk catalogue".into(),
            csv: true,
            saved: None,
        }
    }
}
impl Export {
    fn path(&self) -> Result<PathBuf, String> {
        let base = self.name.trim();
        let ext = if self.csv { "csv" } else { "txt" };
        let name = format!("{base}.{ext}");
        if base.is_empty()
            || base.ends_with('.')
            || name.contains(['/', '\\', ':'])
            || monkey_commander_domain::rename::validate_name(&name).is_some()
        {
            return Err("Enter a valid file name without a path or extension.".into());
        }
        Ok(self.folder.join(name))
    }
    pub(super) fn save(&self, bytes: &[u8]) -> Result<PathBuf, String> {
        let path = self.path()?;
        games::check_portable_path(&path)?;
        safety::check_file(&path, false)?;
        if path.try_exists().map_err(|e| e.to_string())? {
            return Err("That file already exists. Choose a new name.".into());
        }
        monkey_commander_infra::write_new_file(&path, bytes).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

fn cell(value: &str) -> String {
    let mut text = value.replace(['\r', '\n', '\t'], " ");
    if text
        .trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}')
        .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
    {
        text.insert(0, '\'');
    }
    if text.contains([',', '"', ';']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

pub(super) struct ListingText {
    csv: bool,
    limit: usize,
    pub(super) count: usize,
    pub(super) text: String,
}
impl ListingText {
    fn new(csv: bool, limit: usize) -> Self {
        Self {
            csv,
            limit,
            count: 0,
            text: if csv {
                "Image,Label,ID,Entry,Type,Blocks\r\n".into()
            } else {
                String::new()
            },
        }
    }
    fn row(&mut self, src: &Source, label: &str, id: &str, e: &DirectoryEntry) {
        self.count += 1;
        if self.count > self.limit {
            return;
        }
        let image = src.label();
        if self.csv {
            let _ = write!(
                self.text,
                "{},{},{},{},{},{}\r\n",
                cell(&image),
                cell(label),
                cell(id),
                cell(&e.name),
                cell(e.file_type),
                e.blocks
            );
        } else {
            let _ = write!(
                self.text,
                "{:>4}  {:<16} {:3}   {} / {}   {}\r\n",
                e.blocks,
                e.name,
                e.file_type,
                label,
                id,
                image.replace(['\r', '\n'], " ")
            );
        }
    }
}

impl Dialog {
    pub(super) fn render_listing(&self, limit: usize) -> Result<ListingText, String> {
        let mut out = ListingText::new(self.export.csv, limit);
        if self.export.results {
            if let Some(r) = &self.results {
                for h in &r.hits {
                    out.row(&h.source, &h.title, &h.id, &h.entry);
                    if out.text.len() > 32 * 1024 * 1024 {
                        return Err("Listing exceeds 32 MiB. Narrow the search.".into());
                    }
                }
            }
        } else {
            for image in self.images.iter().filter(|s| s.marked) {
                let snap = image
                    .snapshot()
                    .ok_or("Wait for the selected images to load.")?;
                if !snap.report.directory_ok() {
                    return Err(format!(
                        "Cannot confirm the directory of {}. Check the disk or deselect it.",
                        image.source.name()
                    ));
                }
                let d = snap.report.directory.as_ref().unwrap();
                for e in &d.entries {
                    out.row(&image.source, &d.title, &d.id, e);
                    if out.text.len() > 32 * 1024 * 1024 {
                        return Err("Listing exceeds 32 MiB. Select fewer images.".into());
                    }
                }
            }
        }
        Ok(out)
    }

    pub(super) fn listing(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            egui::Frame::new()
                .fill(INPUT_BG())
                .corner_radius(rad(7.))
                .inner_margin(3)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        if ui
                            .add_enabled_ui(self.results.is_some(), |ui| {
                                segment(ui, self.export.results, "Search results")
                                    .on_disabled_hover_text(
                                        "Run Search inside disks first to export matching entries.",
                                    )
                                    .clicked()
                            })
                            .inner
                        {
                            self.export.results = true;
                        }
                        if segment(ui, !self.export.results, "Selected disks").clicked() {
                            self.export.results = false;
                        }
                    });
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.small("New file only");
                icon(ui, Glyph::Check, TEAL);
            });
        });
        let disabled = self.listing_preview(ui);
        bar(ui, |ui| {
            if action(
                ui,
                Glyph::Download,
                if self.export.csv {
                    "Save CSV"
                } else {
                    "Save text"
                },
                Main,
                disabled.as_deref(),
            ) {
                self.notice.clear();
                self.export.saved = None;
                match self
                    .render_listing(usize::MAX)
                    .and_then(|all| self.export.save(all.text.as_bytes()))
                {
                    Ok(path) => self.export.saved = Some(path),
                    Err(e) => self.notice = e,
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if link(ui, Glyph::ArrowLeft, "Back") {
                    self.goto(self.back);
                }
            });
        });
        if let Some(p) = &self.export.saved {
            ui.colored_label(TEAL, format!("Saved {}", p.display()));
        }
    }

    fn listing_preview(&mut self, ui: &mut Ui) -> Option<String> {
        if !self.export.results {
            if self.images.is_empty() {
                ui.weak("Select disk images in a pane or run a search first.");
                return Some("Select disk images or run a search first.".into());
            }
            if self.limit {
                ui.colored_label(YELLOW,"Showing up to 64 pane images. Mark the disks you want before opening Disk tools.");
            }
            let n = self.images.len();
            let cols = if ui.available_width() >= 470. { 2 } else { 1 };
            let limit = if self.more_images {
                n
            } else {
                (cols * 2).min(n)
            };
            let mut names = std::collections::HashSet::new();
            let mut duplicates = std::collections::HashSet::new();
            for image in &self.images {
                let name = image.source.name();
                if !names.insert(name.clone()) {
                    duplicates.insert(name);
                }
            }
            egui::ScrollArea::vertical()
                .id_salt("selected-disks")
                .max_height(134.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for pair in self.images[..limit].chunks_mut(cols) {
                        ui.columns(cols, |columns| {
                            for (image, col) in pair.iter_mut().zip(columns) {
                                let name = image.source.name();
                                let path = image.source.label();
                                let label = if duplicates.contains(&name) {
                                    &path
                                } else {
                                    &name
                                };
                                col.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                layout::option(col, &mut image.marked, label).on_hover_text(path);
                            }
                        });
                    }
                });
            if n > cols * 2 {
                let more = &self.images[cols * 2..];
                let selected = more.iter().filter(|i| i.marked).count();
                let label = if self.more_images {
                    "Fewer disks".to_owned()
                } else {
                    format!(
                        "{} · {selected} selected",
                        layout::count(more.len(), "more disk")
                    )
                };
                if link(
                    ui,
                    if self.more_images {
                        Glyph::ChevronDown
                    } else {
                        Glyph::ChevronRight
                    },
                    &label,
                ) {
                    self.more_images = !self.more_images;
                }
            }
            for i in 0..n {
                if self.images[i].marked && !self.ready(ui, i) {
                    return Some(match &self.images[i].snapshot {
                        Some(Err(e)) => format!(
                            "Cannot read {}. Retry or deselect the disk. {e}",
                            self.images[i].source.name()
                        ),
                        _ => "Wait for the selected disk directories to finish loading.".into(),
                    });
                }
            }
        } else if self
            .results
            .as_ref()
            .is_some_and(|r| r.limited || r.cancelled || r.skipped > 0)
        {
            ui.colored_label(
                YELLOW,
                "Partial search · Only the returned matches are included.",
            );
        }
        let format = |ui: &mut Ui, export: &mut Export| {
            ui.strong("Listing format");
            egui::ComboBox::from_id_salt("listing-format")
                .width(ui.available_width())
                .truncate()
                .selected_text(if export.csv {
                    "CSV · Spreadsheet-safe"
                } else {
                    "Plain text"
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut export.csv, true, "CSV · Spreadsheet-safe");
                    ui.selectable_value(&mut export.csv, false, "Plain text");
                });
        };
        let folder = |ui: &mut Ui, export: &mut Export| {
            backup::local_folder(ui, &mut export.folder, "Save new file in")
        };
        let location = if ui.available_width() >= 475. {
            ui.columns(2, |c| {
                format(&mut c[0], &mut self.export);
                folder(&mut c[1], &mut self.export)
            })
        } else {
            format(ui, &mut self.export);
            folder(ui, &mut self.export)
        };
        if let Err(e) = location {
            self.notice = e;
        }
        ui.horizontal(|ui| {
            ui.label("File name");
            ui.add(
                egui::TextEdit::singleline(&mut self.export.name)
                    .char_limit(180)
                    .desired_width((ui.available_width() - 60.).clamp(72., 380.)),
            );
            ui.weak(if self.export.csv { ".csv" } else { ".txt" });
        });
        let out = match self.render_listing(50) {
            Ok(out) => out,
            Err(e) => {
                ui.colored_label(YELLOW, &e);
                return Some(e);
            }
        };
        ui.horizontal(|ui| {
            ui.strong("Preview");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.small(format!(
                    "{}{}",
                    check::entry_count(out.count),
                    if out.count > 50 {
                        " · first 50 shown"
                    } else {
                        ""
                    }
                ));
            });
        });
        chunk().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = ui.available_width();
            egui::ScrollArea::both()
                .id_salt("listing-preview")
                .max_height((ui.available_height() - 206.).max(130.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_min_width(width);
                    ui.spacing_mut().item_spacing.y = 4.;
                    for (n, line) in out.text.lines().enumerate() {
                        if n > 0 {
                            ui.separator();
                        }
                        let color = if n == 0 && self.export.csv {
                            BLUE()
                        } else {
                            TEXT()
                        };
                        ui.add(
                            egui::Label::new(RichText::new(line).font(disk_mono(12.)).color(color))
                                .extend(),
                        );
                    }
                });
        });
        if self.export.csv {
            ui.small("A leading apostrophe keeps formula-like names as text in spreadsheets.");
        }
        match self.export.path() {
            Ok(path) => {
                ui.horizontal_top(|ui| {
                    icon(ui, Glyph::Folder, YELLOW);
                    ui.add(
                        egui::Label::new(
                            RichText::new(path.display().to_string()).font(semibold(13.)),
                        )
                        .wrap(),
                    );
                });
            }
            Err(e) => {
                ui.colored_label(YELLOW, &e);
                return Some(e);
            }
        }
        let read_only = safety::mode() == safety::Mode::ReadOnly;
        if read_only {
            layout::notice(
                ui,
                Glyph::Info,
                YELLOW,
                "Read Only mode · Preview available. Saving is blocked.",
            );
        } else {
            layout::notice(
                ui,
                Glyph::Check,
                TEAL,
                "Only a new listing will be created. Original images stay unchanged.",
            );
        }
        if read_only {
            Some("Read Only mode blocks writing the listing to your PC.".into())
        } else if out.count == 0 {
            Some("Select a disk with entries or search for matching entries first.".into())
        } else {
            None
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_cells_and_leaf_names() {
        assert_eq!(cell("=READY"), "'=READY");
        assert_eq!(cell(" @cmd"), "' @cmd");
        assert_eq!(cell("a,\"b\""), "\"a,\"\"b\"\"\"");
        for name in ["..\\test", "D:alternate", "a/b", ""] {
            assert!(
                Export {
                    name: name.into(),
                    ..Default::default()
                }
                .path()
                .is_err()
            );
        }
    }
}
