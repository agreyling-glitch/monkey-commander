use super::*;
use monkey_commander_infra::pick;

const BUSY: &str = "Wait for the search to finish or choose Cancel scan to change the search.";

impl Dialog {
    pub(super) fn unavailable(&self) -> Option<String> {
        if self.query.roots.is_empty() {
            return Some("Choose a PC folder or a connected Ultimate first.".into());
        }
        self.query
            .roots
            .iter()
            .filter(|p| is_remote(p))
            .find_map(|p| self.devices.resolve(p).err())
    }

    fn search_source(&mut self, ui: &mut Ui) {
        if self.devices.0.is_empty() {
            return;
        }
        let roots = &mut self.query.roots;
        let label = |paths: &[PathBuf]| {
            let Some(path) = paths.first() else {
                return "Choose a folder".to_owned();
            };
            let mut name = self.devices.label(path);
            if paths.len() > 1 {
                name.push_str(&format!(" + {} more", paths.len() - 1));
            }
            name
        };
        let all = self
            .devices
            .0
            .iter()
            .map(|d| d.site.path("/"))
            .collect::<Vec<_>>();
        let whole = self
            .devices
            .0
            .iter()
            .find(|d| roots.len() == 1 && roots[0] == d.site.path("/"));
        let selected = if all.len() > 1 && *roots == all {
            "All connected Ultimates · All storage".to_owned()
        } else if let Some(device) = whole {
            format!("{} · All storage", device.name)
        } else {
            label(roots)
        };
        ui.horizontal(|ui| {
            ui.weak("Source");
            egui::ComboBox::from_id_salt("disk-source")
                .width(ui.available_width())
                .selected_text(&selected)
                .truncate()
                .show_ui(ui, |ui| {
                    if !self.initial_roots.is_empty()
                        && !(self.initial_roots.len() == 1 && all.contains(&self.initial_roots[0]))
                        && !self
                            .initial_roots
                            .iter()
                            .any(|p| is_remote(p) && self.devices.resolve(p).is_err())
                    {
                        ui.selectable_value(
                            roots,
                            self.initial_roots.clone(),
                            format!("Original selection · {}", label(&self.initial_roots)),
                        );
                    }
                    for d in &self.devices.0 {
                        ui.selectable_value(
                            roots,
                            vec![d.site.path("/")],
                            format!("{} · All storage", d.name),
                        );
                    }
                    if all.len() > 1 {
                        ui.selectable_value(roots, all, "All connected Ultimates · All storage");
                    }
                })
                .response
                .on_hover_text(&selected)
                .on_disabled_hover_text(BUSY);
        });
    }

    fn scan_progress(&self, ui: &mut Ui, scan: &Worker<Results>) {
        let mut status = self.progress.status();
        let stopping = scan.cancelling();
        if stopping {
            status.activity.phase = "Cancelling scan";
        } else if status.activity.phase.is_empty() {
            status.activity.phase = "Preparing search";
        }
        backup::progress(ui, &status.activity);
        ui.horizontal_wrapped(|ui| {
            ui.small(format!(
                "{} · {} checked · {} · {} skipped",
                layout::count(status.folders, "folder"),
                status.images,
                layout::count(status.hits, "result"),
                status.skipped
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(
                    ui,
                    Glyph::Close,
                    if stopping {
                        "Cancelling…"
                    } else {
                        "Cancel scan"
                    },
                    Secondary,
                    stopping.then_some(
                        "Cancellation requested. Waiting for the current read to return.",
                    ),
                ) {
                    scan.cancel();
                }
            });
        });
    }
}

fn filter(ui: &mut Ui, id: &str, selected: &mut usize, options: &[&str]) {
    ui.weak(id);
    egui::ComboBox::from_id_salt(id)
        .selected_text(options[*selected])
        .width(ui.available_width())
        .truncate()
        .show_ui(ui, |ui| {
            for (i, name) in options.iter().enumerate() {
                ui.selectable_value(selected, i, *name);
            }
        })
        .response
        .on_disabled_hover_text(BUSY);
}

impl Dialog {
    pub(super) fn open_hit(&mut self, page: Page) {
        let Some(hit) = self.results.as_ref().and_then(|r| r.hits.get(self.hit)) else {
            return;
        };
        let slot = hit.entry.slot;
        let i = if let Some(i) = self
            .images
            .iter()
            .position(|d| d.source.same_location(&hit.source))
        {
            // Keep a single choice for a pane disk and its search result. A newly
            // pinned digest must be checked on read, even if the pane had a snapshot.
            if self.images[i].source != *hit.source
                || matches!(self.images[i].snapshot, Some(Err(_)))
            {
                if self.read.as_ref().is_some_and(|(index, _)| *index == i) {
                    self.read = None;
                }
                self.images[i].source = (*hit.source).clone();
                self.images[i].snapshot = None;
                self.diff = None;
            }
            i
        } else {
            let image = Image {
                source: (*hit.source).clone(),
                snapshot: None,
                marked: false,
            };
            // One transient slot beyond the pane selection. Keep memory bounded on large searches.
            if self.images.len() > 64 {
                self.read = None;
                self.diff = None;
                self.images[64] = image;
                64
            } else {
                self.images.push(image);
                self.images.len() - 1
            }
        };
        self.choose(i, Some(slot));
        self.sides[self.active] = i;
        self.goto(page);
    }

    pub(super) fn finder(&mut self, ui: &mut Ui) {
        let old = self.query.clone();
        let busy = self.scan.is_some();
        let mut submit = false;
        ui.add_enabled_ui(!busy, |ui| {
            self.search_source(ui);
            if self.query.roots != old.roots {
                self.query.depth = if self.query.roots == self.initial_roots {
                    self.initial_depth
                } else if self.query.roots.iter().any(|p| is_remote(p)) {
                    None
                } else {
                    self.query.depth
                };
            }
            ui.horizontal_wrapped(|ui| {
                let mut checked = true;
                if layout::option(ui, &mut checked, "Inside disk images")
                    .on_disabled_hover_text(BUSY)
                    .changed()
                {
                    self.find = true;
                }
                layout::option(ui, &mut self.query.hidden, "Hidden").on_disabled_hover_text(BUSY);
                let remote = self.query.roots.iter().any(|p| is_remote(p));
                if ui
                    .button(if remote { "Browse PC…" } else { "Browse…" })
                    .on_hover_text("Choose a local folder")
                    .on_disabled_hover_text(BUSY)
                    .clicked()
                {
                    let start = self
                        .query
                        .roots
                        .first()
                        .filter(|path| !is_remote(path) && path.is_dir())
                        .cloned()
                        .unwrap_or_else(config::home);
                    match pick::explorer_folder(0, &start, "Choose a local disk folder", || true) {
                        Ok(Some(folder)) => self.query.roots = vec![folder],
                        Err(e) => self.notice = e,
                        _ => {}
                    }
                }
                if remote {
                    ui.small("ZIP archives · PC only");
                } else {
                    layout::option(ui, &mut self.query.zip, "Include ZIP archives")
                        .on_disabled_hover_text(BUSY);
                }
            });
            if let Some(reason) = self.unavailable() {
                ui.colored_label(YELLOW, reason);
            }
            if self.query.roots.len() > 1 {
                ui.collapsing(
                    layout::count(self.query.roots.len() - 1, "more folder"),
                    |ui| {
                        for root in self.query.roots.iter().skip(1) {
                            short(ui, &self.devices.label(root));
                        }
                    },
                )
                .header_response
                .on_disabled_hover_text(BUSY);
            }
            ui.columns(3, |cols| {
                cols[0].weak("Match");
                let field = cols[0]
                    .add(
                        egui::TextEdit::singleline(&mut self.query.mask)
                            .char_limit(128)
                            .hint_text("Name, * or ?"),
                    )
                    .on_disabled_hover_text(BUSY);
                submit = field.lost_focus() && field.ctx.input(|i| i.key_pressed(Key::Enter));
                filter(
                    &mut cols[1],
                    "Search in",
                    &mut self.query.field,
                    &search::FIELDS,
                );
                filter(
                    &mut cols[2],
                    "File type",
                    &mut self.query.kind,
                    &search::TYPES,
                );
            });
        });
        if old != self.query {
            self.results = None;
            self.skipped = false;
            self.notice.clear();
        }
        if let Some(scan) = &self.scan {
            self.scan_progress(ui, scan);
            return;
        }
        let blocked = self.unavailable();
        ui.horizontal_wrapped(|ui| {
            if let Some(r) = &self.results {
                icon(ui, Glyph::Search, chrome::SYSTEM_BLUE);
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        layout::count(r.hits.len(), "result"),
                        layout::count(r.images, "image")
                    ))
                    .font(semibold(13.))
                    .color(chrome::SYSTEM_BLUE),
                );
                ui.with_layout(
                    Layout::right_to_left(Align::Center).with_main_wrap(true),
                    |ui| {
                        submit |= action(ui, Glyph::Refresh, "Rescan", Plain, blocked.as_deref());
                        if r.skipped > 0
                            && ui
                                .selectable_label(
                                    self.skipped,
                                    RichText::new(format!("{} skipped", r.skipped)).color(ORANGE),
                                )
                                .on_hover_text("Show skipped images and errors")
                                .clicked()
                        {
                            self.skipped = !self.skipped;
                        }
                    },
                );
            } else {
                ui.small("Leave Match blank for all entries.");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    submit |= action(ui, Glyph::Search, "Search", Main, blocked.as_deref());
                });
            }
        });
        if submit && blocked.is_none() {
            let query = self.query.clone();
            self.notice.clear();
            self.skipped = false;
            self.results = None;
            self.progress = Arc::default();
            let progress = self.progress.clone();
            let devices = self.devices.clone();
            self.scan = Some(Worker::start(move |stop| {
                query.run(stop, &progress, &devices)
            }));
            ui.ctx().request_repaint();
            return;
        }
        let Some(r) = &self.results else {
            return;
        };
        if r.cancelled {
            ui.colored_label(
                YELLOW,
                "Scan cancelled · Only matches found before cancellation are shown.",
            );
        }
        if r.limited {
            ui.colored_label(
                YELLOW,
                "Partial scan · narrow the search to see more results.",
            );
        }
        if self.skipped && r.skipped > 0 {
            egui::ScrollArea::vertical()
                .id_salt("skipped")
                .max_height(104.)
                .show(ui, |ui| {
                    for problem in &r.problems {
                        ui.label(problem);
                    }
                    if r.skipped > r.problems.len() {
                        ui.weak("Showing the first 100 warnings.");
                    }
                });
        }
        if r.hits.is_empty() {
            if !r.cancelled && !r.limited {
                ui.weak(if r.skipped > 0 {
                    "No matches in the images that could be checked."
                } else {
                    "No matching entries."
                });
            }
            return;
        }
        let (up, down, mut open, mut view) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::F3),
            )
        });
        self.hit =
            (self.hit.saturating_sub(usize::from(up)) + usize::from(down)).min(r.hits.len() - 1);
        // Reserve the action bar even when the source selector and extra roots are visible.
        let list_height = (ui.available_height() - 82.).max(112.);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("disk-hits")
            .max_height(list_height)
            .auto_shrink([false, true]);
        if std::mem::take(&mut self.scroll_hit) || up || down {
            scroll = scroll.vertical_scroll_offset(self.hit.saturating_sub(1) as f32 * 52.);
        }
        layout::list().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            scroll.show_rows(ui, 52., r.hits.len(), |ui, range| {
                for i in range {
                    let h = &r.hits[i];
                    let name = if is_remote(&h.source.path) {
                        h.source.label()
                    } else {
                        h.source.name()
                    };
                    let label = format!("{} · {} / {}", name, h.title, h.id);
                    let resp = entry_row(
                        ui,
                        self.hit == i,
                        &h.entry,
                        &label,
                        Some((&self.query, r.highlight.as_ref())),
                    )
                    .on_hover_text(format!(
                        "{} · Slot {}\n{}",
                        h.entry.name,
                        h.entry.slot,
                        h.source.label()
                    ));
                    if resp.clicked() || resp.double_clicked() {
                        self.hit = i;
                        open |= resp.double_clicked();
                    }
                }
            });
        });
        ui.add_space((ui.available_height() - 68.).clamp(0., 47.));
        let mut save = false;
        let mut edit = false;
        bar(ui, |ui| {
            view |= action(ui, Glyph::Eye, "F3 · Preview", Main, None);
            open |= action(ui, Glyph::Folder, "Enter · Open disk", Secondary, None);
            let src = &r.hits[self.hit].source;
            edit = edit_button(ui, &src.path, src.in_zip(), self.draft_for(&src.path));
            save = link(ui, Glyph::Download, "Save listing…");
        });
        if edit {
            self.open_hit(EditCopy);
        } else if save {
            self.list(true, &[]);
        } else if view || open {
            self.open_hit(if view { Preview } else { Directory });
        }
    }

    pub(super) fn entries(&mut self, ui: &mut Ui) {
        let image = &self.images[self.current];
        let snap = image.snapshot().unwrap();
        let dir = match &snap.report.directory {
            Err(e) => {
                ui.colored_label(RED, e);
                return;
            }
            Ok(d) => d,
        };
        if !snap.report.directory_ok() {
            ui.colored_label(YELLOW, "Directory may be incomplete. See Check disk.");
        }
        if dir.entries.is_empty() {
            ui.weak("No entries in this directory.");
            if edit_button(
                ui,
                &image.source.path,
                image.source.in_zip(),
                self.draft_for(&image.source.path),
            ) {
                self.goto(EditCopy);
            }
            return;
        }
        let slot = self.slot.get_or_insert(dir.entries[0].slot);
        let Some(entry) = dir.entries.iter().find(|e| e.slot == *slot) else {
            ui.colored_label(RED, "Entry changed. Rescan the disk.");
            return;
        };
        let mut next = None;
        if self.page == Directory {
            ui.label(disk_text(format!(
                "{} · ID {} · {} entries",
                dir.title,
                dir.id,
                dir.entries.len()
            )));
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt(("slots", self.current))
                .auto_shrink([false, true])
                .max_height((ui.available_height() - 82.).max(112.));
            if std::mem::take(&mut self.scroll_slot)
                && let Some(i) = dir.entries.iter().position(|e| e.slot == *slot)
            {
                scroll = scroll.vertical_scroll_offset(i.saturating_sub(1) as f32 * 52.);
            }
            layout::list().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.;
                scroll.show_rows(ui, 52., dir.entries.len(), |ui, range| {
                    for i in range {
                        let e = &dir.entries[i];
                        let detail = format!(
                            "Slot {} · {}",
                            e.slot,
                            e.data_size
                                .map_or("Size unknown".into(), |n| format!("{n} bytes"))
                        );
                        let r = entry_row(ui, *slot == e.slot, e, &detail, None)
                            .on_hover_text(format!("{} · {detail}", e.name));
                        if r.clicked() {
                            *slot = e.slot;
                            if r.double_clicked() {
                                next = Some(Preview);
                            }
                        }
                    }
                });
            });
            if ui.input(|i| i.key_pressed(Key::F3)) {
                next = Some(Preview);
            }
        } else {
            ui.weak("Entry");
            let mut label = format!("{} · {}", entry.name, image.source.name());
            if dir
                .entries
                .iter()
                .any(|e| e.slot != entry.slot && e.name == entry.name)
            {
                label.push_str(&format!(" · slot {}", entry.slot));
            }
            egui::ComboBox::from_id_salt("disk-entry")
                .width(ui.available_width())
                .selected_text(label)
                .truncate()
                .show_ui(ui, |ui| {
                    for e in &dir.entries {
                        ui.selectable_value(
                            slot,
                            e.slot,
                            disk_text(format!("{} · {} · slot {}", e.name, e.file_type, e.slot)),
                        );
                    }
                });
            if !snap.report.sectors.is_empty() && !snap.report.trusted(*slot) {
                ui.colored_label(
                    YELLOW,
                    "Unverified chain · Check disk for details before relying on these bytes.",
                );
            }
            if self.file.key != Some((self.current, *slot)) {
                self.file = FileView {
                    key: Some((self.current, *slot)),
                    data: Some(image.source.format.extract_file(&snap.bytes, *slot)),
                    ..Default::default()
                };
            }
            match self.file.data.as_ref().unwrap() {
                Err(e) => {
                    ui.colored_label(YELLOW, e);
                }
                Ok(bytes) => {
                    let prg = dir
                        .entries
                        .iter()
                        .any(|e| e.slot == *slot && e.file_type == "PRG");
                    ui.push_id((self.current, *slot), |ui| {
                        preview::hex::show_disk(
                            ui,
                            bytes,
                            prg,
                            &mut self.file.nav,
                            (ui.available_height() - 82.).max(165.),
                        )
                    });
                }
            }
        }
        let resume = self.draft_for(&image.source.path);
        bar(ui, |ui| {
            if self.page == Directory {
                if edit_button(ui, &image.source.path, image.source.in_zip(), resume) {
                    next = Some(EditCopy);
                }
                if action(ui, Glyph::Eye, "F3 · Preview", Main, None) {
                    next = Some(Preview);
                }
                if link(ui, Glyph::Download, "Save disk listing…") {
                    next = Some(Listing);
                }
                if link(ui, Glyph::Check, "Check disk") {
                    next = Some(Check);
                }
            } else {
                if action(ui, Glyph::Download, "Save disk listing…", Main, None) {
                    next = Some(Listing);
                }
                if action(ui, Glyph::Folder, "Show in disk", Secondary, None) {
                    self.scroll_slot = true;
                    next = Some(Directory);
                }
                if link(ui, Glyph::Check, "Check disk") {
                    next = Some(Check);
                }
                if self.results.is_some() {
                    ui.with_layout(
                        Layout::left_to_right(Align::Center).with_main_wrap(true),
                        |ui| {
                            if link(ui, Glyph::ArrowLeft, "Back to search") {
                                next = Some(Search);
                            }
                        },
                    );
                }
            }
        });
        if let Some(page) = next {
            if page == Listing {
                self.list(false, &[self.current]);
            } else {
                self.goto(page);
            }
        }
    }
}

fn highlight(
    job: &mut egui::text::LayoutJob,
    text: &str,
    pattern: Option<&regex::Regex>,
    font: egui::FontId,
    color: Color32,
) {
    let plain = egui::TextFormat::simple(font, color);
    let mut pos = 0;
    if let Some(pattern) = pattern {
        for m in pattern.find_iter(text) {
            job.append(&text[pos..m.start()], 0., plain.clone());
            job.append(
                m.as_str(),
                0.,
                egui::TextFormat {
                    background: mix(BLUE(), INPUT_BG(), 0.53),
                    color: TEXT(),
                    ..plain.clone()
                },
            );
            pos = m.end();
        }
    }
    job.append(&text[pos..], 0., plain);
}

fn entry_row(
    ui: &mut Ui,
    selected: bool,
    e: &DirectoryEntry,
    detail: &str,
    search: Option<(&Query, Option<&regex::Regex>)>,
) -> Response {
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
    res.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            selected,
            format!("{} · {} · slot {}", e.name, detail, e.slot),
        )
    });
    let p = ui.painter();
    if selected || res.hovered() || res.has_focus() {
        p.rect_filled(r, rad(4.), if selected { BLUE_SOFT() } else { TRACK() });
    }
    if selected {
        p.rect_filled(Rect::from_min_size(r.min, vec2(3., 52.)), 2., BLUE());
    }
    p.hline(r.x_range(), r.bottom(), Stroke::new(1., BORDER()));
    icons::glyph(
        p,
        Rect::from_center_size(pos2(r.left() + 19., r.center().y), vec2(16., 16.)),
        if e.file_type == "PRG" {
            Glyph::PlayPause
        } else {
            Glyph::Document
        },
        if selected {
            BLUE()
        } else {
            chrome::SYSTEM_BLUE
        },
    );
    let clip = p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 88., r.bottom())));
    let mut title = egui::text::LayoutJob::default();
    let pattern = search.and_then(|(q, re)| if matches!(q.field, 0 | 1) { re } else { None });
    highlight(
        &mut title,
        if e.name.is_empty() {
            "(unnamed)"
        } else {
            &e.name
        },
        pattern,
        semibold(13.),
        TEXT(),
    );
    let mut sub = egui::text::LayoutJob::default();
    if let Some((q, re)) = search
        && let Some((image, metadata)) = detail.rsplit_once(" · ")
        && let Some((label, id)) = metadata.rsplit_once(" / ")
    {
        sub.append(
            &format!("{image} · "),
            0.,
            egui::TextFormat::simple(regular(12.), TEXT_SOFT()),
        );
        highlight(
            &mut sub,
            label,
            if matches!(q.field, 0 | 2) { re } else { None },
            regular(12.),
            TEXT_SOFT(),
        );
        sub.append(
            " / ",
            0.,
            egui::TextFormat::simple(regular(12.), TEXT_SOFT()),
        );
        highlight(
            &mut sub,
            id,
            if matches!(q.field, 0 | 3) { re } else { None },
            regular(12.),
            TEXT_SOFT(),
        );
    } else {
        highlight(&mut sub, detail, None, regular(12.), TEXT_SOFT());
    }
    clip.galley(r.min + vec2(36., 8.), p.layout_job(title), TEXT());
    clip.galley(r.min + vec2(36., 27.), p.layout_job(sub), TEXT_SOFT());
    p.text(
        r.right_top() + vec2(-11., 8.),
        Align2::RIGHT_TOP,
        e.file_type,
        semibold(13.),
        TEXT(),
    );
    p.text(
        r.right_top() + vec2(-11., 27.),
        Align2::RIGHT_TOP,
        layout::count(e.blocks as usize, "block"),
        regular(12.),
        TEXT_SOFT(),
    );
    res
}
