use super::*;
#[path = "missing_view.rs"]
mod missing_view;
#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;

pub(in crate::app::games) struct Manager {
    sources: Vec<Source>,
    backups: Vec<PathBuf>,
    page: Page,
    message: String,
    error: String,
    path: String,
    scope: Option<PathBuf>,
}

enum Page {
    Folders,
    Backups,
    Choose(Choice),
    Working(Worker),
    Preview(Box<Review>),
    Restore(PathBuf),
}

#[derive(Copy, Clone)]
enum Choice {
    Group,
    Add,
    Replace(usize),
}

struct Worker {
    progress: Arc<Progress>,
    approved_keep: Option<bool>,
    job: Option<JoinHandle<Result<Plan, String>>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

struct Review {
    plan: Plan,
    keep: bool,
    rows: Vec<Row>,
    counts: [usize; 10],
    filter: usize,
    search: String,
    confirm: bool,
}

const LABELS: [&str; 10] = [
    "All",
    "New",
    "Updated",
    "Unchanged",
    "Missing",
    "Review",
    "Saves",
    "Existing",
    "Incomplete",
    "Unavailable",
];
struct Row {
    kind: usize,
    label: String,
    old: Option<usize>,
    detail: String,
    search: String,
    saved: bool,
}

impl Review {
    fn new(plan: Plan) -> Self {
        if matches!(plan.op, Operation::Cleanup(_)) {
            return Self::missing_files(plan);
        }
        let mut rows = Vec::new();
        let mut counts = [0; 10];
        let mut push = |kind: usize, old: Option<usize>, new: Option<usize>| {
            let saved = old.is_some_and(|i| plan.protected.contains(&i));
            let before = old.map(|i| &plan.old[i]);
            let after = new.map(|j| &plan.incoming[j]);
            let g = before.or(after).unwrap();
            let mut label = format!("{}  ·  {}", g.title, g.format());
            if let Some(new) = after
                && new.title != g.title
            {
                label.push_str(&format!("  →  {}", new.title));
            }
            if let Some(parent) = after.unwrap_or(g).files[0]
                .parent()
                .and_then(Path::file_name)
            {
                let name = parent.to_string_lossy();
                if name.len() > 1 && name.len() < 26 {
                    label.push_str(&format!("  ·  {name}"));
                }
            }
            let mut detail = String::new();
            if let Some(orig) = before {
                detail.push_str(&orig.location());
                if orig.files.len() > 1 {
                    for f in &orig.files[1..] {
                        detail.push_str(&format!("\n{}", f.display()));
                    }
                }
            }
            if let Some(game) = after {
                if !detail.is_empty() {
                    detail.push_str("\n→ ");
                }
                detail.push_str(&game.location());
                for f in &game.files[1..] {
                    detail.push_str(&format!("\n{}", f.display()));
                }
            }
            if saved {
                detail.push_str("\nKeep the original files for their saves.");
            }
            if kind == 5 {
                detail.push_str("\nAmbiguous or unreadable. No history will be transferred.");
            }
            counts[0] += 1;
            counts[kind] += 1;
            if saved {
                counts[6] += 1;
            }
            let search = format!("{label} {detail}").to_lowercase();
            rows.push(Row {
                kind,
                label,
                detail,
                search,
                saved,
                old,
            });
        };
        for &(i, j, same) in &plan.diff.pairs {
            push(if same { 3 } else { 2 }, Some(i), Some(j));
        }
        let uncertain = plan.diff.ambiguous.iter().copied().collect::<HashSet<_>>();
        for &i in &plan.diff.missing {
            push(if uncertain.contains(&i) { 5 } else { 4 }, Some(i), None);
        }
        for &j in &plan.diff.added {
            push(
                if plan.existing.contains_key(&j) { 7 } else { 1 },
                None,
                Some(j),
            );
        }
        rows.sort_by(|a, b| a.search.cmp(&b.search));
        Self {
            plan,
            keep: true,
            rows,
            counts,
            filter: 0,
            search: String::new(),
            confirm: false,
        }
    }

    fn removed(&self) -> usize {
        self.plan
            .diff
            .missing
            .iter()
            .filter(|&&i| !self.plan.keep_old(i, self.keep))
            .count()
    }

    fn summary(&self) -> String {
        let removed = self.removed();
        match self.plan.op {
            Operation::Cleanup(_) => format!("{removed} selected"),
            Operation::Add(_) => format!(
                "{} new entries. Existing locations stay as they are.",
                self.counts[1]
            ),
            Operation::Remove(_) => format!(
                "Forget {removed} entries. Keep {}. Game files and saves stay on disk.",
                self.plan.old.len() - removed
            ),
            Operation::Replace(..) => {
                let matched = self.plan.diff.pairs.len();
                let retained = self.plan.old.len() - matched - removed
                    + self
                        .plan
                        .diff
                        .pairs
                        .iter()
                        .filter(|&&(i, _, _)| self.plan.protected.contains(&i))
                        .count();
                format!(
                    "Transfer {matched} matches  ·  Add {}  ·  Keep {retained} originals  ·  Forget {removed}",
                    self.counts[1]
                )
            }
        }
    }

    fn draw(&mut self, ui: &mut Ui) -> bool {
        let remove = self.plan.op.removes();
        let apply = match self.plan.op {
            Operation::Cleanup(_) => return self.draw_missing(ui),
            Operation::Add(_) => "Add collection",
            Operation::Replace(..) => "Replace collection",
            Operation::Remove(_) => "Remove collection",
        };
        if self.confirm {
            panels::section(
                ui,
                if remove { Glyph::Trash } else { Glyph::Check },
                apply,
                |ui| {
                    self.paths(ui);
                    ui.separator();
                    ui.strong(self.summary());
                    if matches!(self.plan.op, Operation::Replace(..)) {
                        ui.label("Matched games keep their favourites, history, profiles and artwork. Keep the old files for retained versions and any linked pictures.");
                    } else if remove {
                        ui.label("Entries you forget lose their library history and preferences.");
                    }
                    if self.counts[6] > 0 {
                        if remove && !self.keep {
                            ui.colored_label(YELLOW,"Saved games may become unlinked. You will need the original collection to use them.");
                        } else {
                            ui.colored_label(
                                TEAL,
                                format!(
                                    "Keeping {} original entries for saved games.",
                                    self.counts[6]
                                ),
                            );
                        }
                    }
                    ui.label("Monkey Commander will back up the whole catalogue first. You can restore it under Backups. No game files or saves will be changed.");
                },
            );
            ui.add_space(6.);
            return ui
                .horizontal(|ui| {
                    if ui.button("Back to preview").clicked() {
                        self.confirm = false;
                    }
                    action(ui, apply, remove)
                })
                .inner;
        }
        self.paths(ui);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 7.;
            ui.spacing_mut().item_spacing.x = 4.;
            for (kind, n) in self.counts.iter().enumerate() {
                if *n == 0 {
                    continue;
                }
                let label = if remove && kind == 4 {
                    "Selected"
                } else {
                    LABELS[kind]
                };
                if ui
                    .selectable_value(&mut self.filter, kind, format!("{label}  {n}"))
                    .changed()
                {
                    self.search.clear();
                }
            }
        });
        ui.horizontal(|ui| {
            let search = egui::TextEdit::singleline(&mut self.search)
                .hint_text("Find a title, file or subfolder…")
                .desired_width((ui.available_width() * 0.52).max(160.));
            ui.add(search);
            if !self.search.is_empty()
                && icon_btn(ui, Glyph::Close, TEXT_SOFT(), "Clear search").clicked()
            {
                self.search.clear();
            }
            ui.small("Hover over an entry for full paths.");
        });
        let term = self.search.trim().to_lowercase();
        let rows: Vec<_> = self
            .rows
            .iter()
            .filter(|r| {
                (self.filter == 0 || self.filter == r.kind || self.filter == 6 && r.saved)
                    && (term.is_empty() || r.search.contains(&term))
            })
            .collect();
        let footer = if remove && !self.keep && self.counts[6] > 0 {
            157.
        } else {
            134.
        };
        let h = (ui.available_height() - footer).max(95.);
        egui::Frame::new()
            .fill(NAV_BG())
            .corner_radius(8.)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(h);
                if rows.is_empty() {
                    ui.weak("No matching entries.");
                }
                egui::ScrollArea::vertical()
                    .id_salt(("changes", self.filter, &term))
                    .max_height(h)
                    .auto_shrink([false, false])
                    .show_rows(ui, 25., rows.len(), |ui, range| {
                        for index in range {
                            let row = rows[index];
                            let keep = row.old.is_some_and(|i| {
                                if row.kind == 4 || row.kind == 5 {
                                    self.plan.keep_old(i, self.keep)
                                } else {
                                    row.saved
                                }
                            });
                            let (text, color) = match row.kind {
                                1 => ("New", TEAL),
                                2 => ("Updated", BLUE()),
                                3 => ("Unchanged", TEXT_SOFT()),
                                4 if remove => ("Selected", TEXT_SOFT()),
                                4 => ("Missing", YELLOW),
                                5 => ("Review", ORANGE),
                                _ => ("Existing", TEXT_SOFT()),
                            };
                            let line = ui.horizontal(|ui| {
                                ui.set_height(25.);
                                ui.allocate_ui_with_layout(
                                    vec2(95., 25.),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.set_width(95.);
                                        ui.colored_label(color, text);
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if row.saved {
                                        ui.colored_label(
                                            if keep { TEAL } else { YELLOW },
                                            if keep {
                                                "Keep for saves"
                                            } else {
                                                "Unlink saves"
                                            },
                                        );
                                    } else if row.kind == 4 || row.kind == 5 {
                                        ui.colored_label(
                                            if keep { TEXT_SOFT() } else { ORANGE },
                                            if keep { "Keep original" } else { "Forget" },
                                        );
                                    }
                                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                        ui.add(egui::Label::new(&row.label).truncate());
                                    });
                                });
                            });
                            let response = ui.interact(
                                line.response.rect,
                                ui.scope_id().with(("source-row", index)),
                                Sense::click(),
                            );
                            let popup = egui::Popup::menu(&response);
                            if !popup.is_open() {
                                response.on_hover_text(&row.detail);
                            }
                            popup.show(|ui| {
                                ui.set_max_width(
                                    (ui.ctx().content_rect().width() - 80.).clamp(200., 650.),
                                );
                                ui.strong(&row.label);
                                ui.add(egui::Label::new(&row.detail).wrap().selectable(true));
                            });
                        }
                    });
            });
        ui.add_space(3.);
        match self.plan.op {
            Operation::Remove(_) if self.counts[6] > 0 => {
                ui.checkbox(&mut self.keep, "Keep entries with saved games");
                if !self.keep {
                    ui.colored_label(YELLOW, "Forgetting these entries can unlink saved games.");
                }
            }
            Operation::Replace(..) if !self.plan.diff.missing.is_empty() => {
                ui.checkbox(&mut self.keep,"Keep unmatched originals").on_hover_text("Clear to forget unmatched entries without history, custom settings, artwork or saves.");
            }
            _ => {}
        }
        let can_apply = if remove {
            self.removed() > 0
        } else {
            !self.plan.incoming.is_empty()
        };
        ui.horizontal(|ui| {
            ui.add_enabled_ui(can_apply, |ui| {
                if action(ui, "Review changes…", false) {
                    self.confirm = true;
                }
            });
            let summary = self.summary();
            ui.add(egui::Label::new(&summary).truncate())
                .on_hover_text(summary);
        });
        false
    }

    fn paths(&self, ui: &mut Ui) {
        let path = |ui: &mut Ui, label: &str, value: String| {
            ui.horizontal(|ui| {
                ui.strong(label);
                ui.add(egui::Label::new(&value).truncate())
                    .on_hover_text(value);
            });
        };
        match &self.plan.op {
            Operation::Cleanup(_) => {}
            Operation::Replace(a, b) => {
                path(ui, "From", a.display().to_string());
                path(ui, "To", b.display().to_string());
            }
            Operation::Remove(r) => path(ui, "Remove", r.label()),
            Operation::Add(p) => path(ui, "Add", p.display().to_string()),
        }
    }
}

fn action(ui: &mut Ui, label: &str, danger: bool) -> bool {
    let fill = if danger { RED } else { BLUE() };
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(semibold(13.))
                .color(on_accent(fill)),
        )
        .fill(fill)
        .min_size(vec2(0., 30.)),
    )
    .clicked()
}

fn source_card(ui: &mut Ui, source: &Source) -> (bool, bool) {
    let (icon, label) = match &source.root {
        Root::Local(_) => (Glyph::Folder, "Local PC"),
        Root::Ultimate(path) if url::split(path).is_some_and(|(_,p)| usb::volume(&p).is_some()) => (Glyph::Drive, "Ultimate USB"),
        Root::Ultimate(_) => (Glyph::Drive, "Ultimate SD"),
        Root::Assembly => (Glyph::Cloud, "Online"),
    };
    let name = source.root.label();
    let titles = source.titles;
    let entries = source.ids.len();
    let details = format!(
        "{label}  ·  {titles} {}  ·  {entries} {}{}",
        if titles == 1 { "title" } else { "titles" },
        if entries == 1 { "entry" } else { "entries" },
        if source.inferred {
            "  ·  Inferred"
        } else {
            ""
        }
    );
    let mut remove = false;
    let mut replace = false;
    egui::Frame::new()
        .fill(NAV_BG())
        .stroke(Stroke::new(1., theme::BORDER()))
        .corner_radius(9.)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(26., 26.), Sense::hover());
                icons::glyph(ui.painter(), r.shrink(2.), icon, BLUE());
                ui.add(egui::Label::new(RichText::new(&name).font(semibold(14.))).truncate())
                    .on_hover_text(&name);
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                ui.label(RichText::new(details).small().color(TEXT_SOFT()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    remove = ui
                        .button("Remove…")
                        .on_hover_text("Review entries before removing them from the catalogue.")
                        .clicked();
                    replace = matches!(source.root, Root::Local(_))
                        && ui.button("Replace collection…").clicked();
                });
            });
        });
    (replace, remove)
}

impl Manager {
    pub(in crate::app::games) fn open(lib: &Library) -> Self {
        Self {
            sources: inventory(lib),
            backups: lib.path.as_deref().map(backup::list).unwrap_or_default(),
            page: Page::Folders,
            message: String::new(),
            error: String::new(),
            path: String::new(),
            scope: None,
        }
    }
    fn choose(&mut self, choice: Choice) {
        self.page = Page::Choose(choice);
        self.path.clear();
        self.error.clear();
        self.message.clear();
    }

    fn start(&mut self, lib: &Library, op: Operation, ids: Vec<usize>) {
        let Some(library) = lib.path.clone() else {
            self.error = "Library file unavailable.".into();
            return;
        };
        let db = lib.db.clone();
        let freeze = lib.freezer.root.clone();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let job = std::thread::spawn(move || Plan::build(op, ids, &db, &library, &freeze, &p));
        self.page = Page::Working(Worker {
            progress,
            job: Some(job),
            approved_keep: None,
        });
        self.error.clear();
        self.message.clear();
    }

    fn folders(&mut self, ui: &mut Ui, lib: &Library) {
        ui.horizontal_wrapped(|ui| {
            if action(ui, "Add folder…", false) {
                self.choose(Choice::Add);
            }
            if ui
                .button("Choose existing folder…")
                .on_hover_text("Select a parent folder or subfolder from an earlier import.")
                .clicked()
            {
                self.choose(Choice::Group);
            }
            if ui.button("Find missing files…")
                .on_hover_text("Check local game and music files. Review missing entries before removing them.")
                .clicked() {
                let cleanup=Cleanup {folder:self.scope.clone(),..Default::default()};
                self.start(lib,Operation::Cleanup(Box::new(cleanup)),vec![]);
            }
            ui.small(if self.sources.len() == 1 {
                "1 collection".to_owned()
            } else {
                format!("{} collections", self.sources.len())
            });
        });
        if self.sources.iter().any(|s| s.inferred) {
            ui.weak("Earlier scans are grouped by path. Use Choose existing folder to adjust the scope.");
        }
        let mut replace = None;
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("library-source-folders")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.sources.is_empty() {
                    ui.label("Use Add folder to preview your first collection.");
                }
                for (i, source) in self.sources.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        let result = source_card(ui, source);
                        if result.0 {
                            replace = Some(i);
                        }
                        if result.1 {
                            remove = Some(i);
                        }
                    });
                }
            });
        if let Some(i) = replace {
            self.choose(Choice::Replace(i));
        }
        if let Some(i) = remove {
            let s = &self.sources[i];
            self.start(lib, Operation::Remove(s.root.clone()), s.ids.clone());
        }
    }

    fn choose_folder(&mut self, ui: &mut Ui, lib: &Library, choice: Choice) {
        let (title, hint) = match choice {
            Choice::Replace(_) => (
                "Choose the replacement folder",
                "Include all the formats you want to migrate. Subfolders are scanned automatically.",
            ),
            Choice::Add => (
                "Add a folder",
                "The preview lists new files and disk sets. Existing entries stay in place.",
            ),
            Choice::Group => (
                "Select part of your catalogue",
                "Choose a folder already in your library. This only changes the selection on this screen.",
            ),
        };
        panels::section(ui, Glyph::Folder, title, |ui| {
            let mut start = PathBuf::new();
            if let Choice::Replace(i) = choice {
                let source = &self.sources[i];
                if let Root::Local(dir) = &source.root {
                    start = dir.parent().unwrap_or(dir).to_owned();
                }
                ui.strong(format!("Replacing {} entries", source.ids.len()));
                ui.label(source.root.label());
                ui.separator();
            }
            ui.label(hint);
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 118.).max(160.);
                ui.add(
                    egui::TextEdit::singleline(&mut self.path)
                        .desired_width(width)
                        .hint_text("Paste a folder path or browse…"),
                );
                if ui.button("Browse…").clicked() {
                    match pick::explorer_folder(0, &start, title, || true) {
                        Ok(Some(p)) => self.path = p.display().to_string(),
                        Err(e) => self.error = e,
                        _ => {}
                    }
                }
            });
            ui.add_space(6.);
            let path = PathBuf::from(self.path.trim().trim_matches('"'));
            let button = if matches!(choice, Choice::Group) {
                "Show collection"
            } else {
                "Preview changes"
            };
            let submit =
                ui.add_enabled_ui(!path.as_os_str().is_empty(), |ui| action(ui, button, false));
            if !submit.inner {
                return;
            }
            match choice {
                Choice::Replace(i) => {
                    let source = &self.sources[i];
                    if let Root::Local(from) = &source.root {
                        self.start(
                            lib,
                            Operation::Replace(from.clone(), path),
                            source.ids.clone(),
                        );
                    }
                }
                Choice::Add => self.start(lib, Operation::Add(path), vec![]),
                Choice::Group => {
                    let ids = local_ids(&lib.db, &path);
                    if !path.is_absolute() || ids.is_empty() {
                        self.error = "No library entries were found under that PC folder.".into();
                    } else {
                        let n = ids.len();
                        self.scope = Some(path.clone());
                        self.sources = vec![Source::from_ids(lib, Root::Local(path), false, ids)];
                        self.page = Page::Folders;
                        self.message = format!(
                            "Showing {n} entries under your selected folder. Choose All folders to reset."
                        );
                        self.error.clear();
                    }
                }
            }
        });
    }

    fn draw_backups(&mut self, ui: &mut Ui, lib: &Library) {
        ui.label(
            "Restore a complete catalogue, including favourites, play history and preferences.",
        );
        if let Some(path) = &lib.path {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.backups.is_empty(),
                        egui::Button::new("Open backup folder"),
                    )
                    .clicked()
                    && let Err(e) = fsops::open_external(&path.with_file_name("Library backups"))
                {
                    self.error = e.to_string();
                }
                ui.small("Game files, artwork and save data are stored separately.");
            });
        }
        if self.backups.is_empty() {
            ui.weak("No backups yet. Applying a change here creates one automatically.");
        }
        egui::ScrollArea::vertical()
            .id_salt("backup-list")
            .show(ui, |ui| {
                for file in &self.backups {
                    ui.horizontal(|ui| {
                        ui.label(
                            file.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .as_ref(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Restore…").clicked() {
                                self.page = Page::Restore(file.clone());
                            }
                        });
                    });
                    ui.separator();
                }
            });
    }

    fn commit(&mut self, lib: &mut Library, verified: Option<(Plan, bool)>) -> Result<(), String> {
        let path = lib.path.as_deref().ok_or("Library is unavailable.")?;
        let (next, message) = match (verified, &self.page) {
            (None, Page::Restore(file)) => (
                backup::restore(path, &lib.db, file)?,
                "Catalogue restored. The previous catalogue is under Backups.".to_owned(),
            ),
            (None, Page::Preview(_)) => {
                let Page::Preview(r) = std::mem::replace(&mut self.page, Page::Folders) else {
                    unreachable!()
                };
                let library = path.to_owned();
                let freeze = lib.freezer.root.clone();
                let progress = Arc::new(Progress::default());
                let p = progress.clone();
                let approved_keep = Some(r.keep);
                let plan = r.plan;
                let job = std::thread::spawn(move || {
                    plan.verify(&library, &freeze, &p)?;
                    Ok(plan)
                });
                self.page = Page::Working(Worker {
                    progress,
                    job: Some(job),
                    approved_keep,
                });
                return Ok(());
            }
            (Some((plan, keep)), _) => {
                let next = plan.updated(&lib.db, keep)?;
                backup::apply(path, &lib.db, &next)?;
                let message = if let Operation::Cleanup(c) = &plan.op {
                    format!(
                        "Removed {}. Use Backups to undo this change.",
                        missing_view::entry_count(c.selected.len())
                    )
                } else {
                    "Catalogue updated. Use Backups to undo this change.".to_owned()
                };
                (next, message)
            }
            _ => return Err("Preview changes first.".into()),
        };
        lib.db = next;
        lib.filter = lib.db.category.min(CONTINUE);
        lib.query.clear();
        lib.metadata.genre.clear();
        lib.status = message.clone();
        lib.reselect = true;
        lib.selected = 0;
        lib.disk = 0;
        lib.tab = 0;
        lib.covers.clear();
        lib.states.select(None);
        lib.rebuild();
        lib.detect_copies();
        *self = Self::open(lib);
        self.message = message;
        Ok(())
    }

    fn show(&mut self, ui: &mut Ui, lib: &mut Library) -> bool {
        if matches!(&self.page,Page::Working(w) if w.job.as_ref().is_some_and(|j|j.is_finished()))
            && let Page::Working(mut w) = std::mem::replace(&mut self.page, Page::Folders)
        {
            let result = w
                .job
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("The preview worker stopped.".into()));
            if !w.progress.stop.load(Ordering::Relaxed) {
                match result {
                    Ok(p) if w.approved_keep.is_some() => {
                        if let Err(e) = self.commit(lib, Some((p, w.approved_keep.unwrap()))) {
                            self.error = e;
                        }
                    }
                    Ok(p) => self.page = Page::Preview(Box::new(Review::new(p))),
                    Err(e) => self.error = e,
                }
            }
        }
        let main = matches!(self.page, Page::Folders | Page::Backups);
        let mut back = false;
        ui.horizontal(|ui| {
            if icon_btn(
                ui,
                Glyph::ArrowLeft,
                TEXT_SOFT(),
                if main {
                    "Return to Game Library"
                } else {
                    "Cancel and go back"
                },
            )
            .clicked()
            {
                back = true;
            }
            ui.heading("Library Sources");
            if main {
                ui.separator();
                if ui
                    .selectable_label(
                        self.scope.is_none() && matches!(self.page, Page::Folders),
                        "All folders",
                    )
                    .clicked()
                {
                    *self = Self::open(lib);
                }
                if ui
                    .selectable_label(
                        matches!(self.page, Page::Backups),
                        format!("Backups  {}", self.backups.len()),
                    )
                    .clicked()
                {
                    *self = Self::open(lib);
                    self.page = Page::Backups;
                }
            } else {
                ui.label(match self.page {
                    Page::Choose(_) => "Choose a folder",
                    Page::Working(_) => "Checking files",
                    Page::Restore(_) => "Restore backup",
                    Page::Preview(ref r) if matches!(r.plan.op, Operation::Cleanup(_)) => {
                        "Find missing files"
                    }
                    _ => "Preview",
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(if main { "Done" } else { "Cancel" }).clicked() {
                    back = true;
                }
            });
        });
        ui.separator();
        if back
            || (!egui::Popup::is_any_open(ui.ctx())
                && ui.input(|i| i.key_pressed(egui::Key::Escape)))
        {
            if main {
                return false;
            }
            *self = Self::open(lib);
            return true;
        }
        if !self.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.error).color(YELLOW)).truncate())
                .on_hover_text(&self.error);
        }
        if !self.message.is_empty() {
            ui.colored_label(TEAL, &self.message);
        }
        let mut commit = false;
        match &mut self.page {
            Page::Folders => self.folders(ui, lib),
            Page::Backups => self.draw_backups(ui, lib),
            Page::Choose(choice) => {
                let c = *choice;
                self.choose_folder(ui, lib, c);
            }
            Page::Working(w) => {
                let n = w.progress.total.load(Ordering::Relaxed);
                ui.add_space(28.);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    if n > 0 {
                        let count = w.progress.done.load(Ordering::Relaxed);
                        ui.heading(if w.progress.checking_locations.load(Ordering::Relaxed) {
                            "Checking file locations"
                        } else {
                            "Comparing game files"
                        });
                        ui.add(
                            egui::ProgressBar::new(count as f32 / n as f32)
                                .desired_width(380.)
                                .text(format!("{count} of {n} entries")),
                        );
                    } else if w.progress.checking_saves.load(Ordering::Relaxed) {
                        ui.heading("Checking saved games");
                    } else {
                        ui.heading("Scanning folders");
                    }
                    if w.approved_keep.is_some() {
                        ui.weak("Rechecking files and save links before applying your changes.");
                    } else {
                        ui.weak("The library stays unchanged until you approve the preview.");
                    }
                });
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(90));
            }
            Page::Preview(r) => commit = r.draw(ui),
            Page::Restore(file) => {
                panels::section(
                    ui,
                    Glyph::Archive,
                    "Restore the complete catalogue?",
                    |ui| {
                        ui.strong(file.file_name().unwrap_or_default().to_string_lossy());
                        ui.label("All catalogue changes since this backup will be replaced. A new backup preserves the current catalogue first. Your games and saved files stay in place.");
                        if action(ui, "Restore catalogue", true) {
                            commit = true;
                        }
                    },
                );
            }
        }
        if commit && let Err(e) = self.commit(lib, None) {
            self.error = e;
        }
        true
    }
}

impl Library {
    pub(in crate::app::games) fn show_sources(&mut self, ui: &mut Ui) {
        if let Some(mut manager) = self.source_manager.take()
            && manager.show(ui, self)
        {
            self.source_manager = Some(manager);
        }
    }
}
