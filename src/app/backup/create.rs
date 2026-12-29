use super::*;
use store::Change;

#[cfg(test)]
mod tests;

// A compact, non-interactive source marker. Use the connection's accent on
// the badge, never guess the hardware model from a user-supplied name.
pub(in crate::app) fn computer(ui: &mut Ui, t: &UltimateTarget) {
    let width = ui.available_width().min(193.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), width * 0.4), Sense::hover());
    let p = ui.painter();
    let s = width / 200.;
    let pt = |x: f32, y: f32| pos2(r.center().x + (x - 100.) * s, r.top() + y * s);
    let panel = |x, y, w, h, rad, color| {
        p.rect_filled(Rect::from_min_size(pt(x, y), vec2(w, h) * s), rad, color);
    };
    let c = Color32::from_rgb;
    let accent = t
        .accent
        .map(identity::rgb)
        .unwrap_or_else(|| identity::automatic(&t.site.host));
    panel(1., 56., 198., 21., 6., c(118, 98, 82));
    p.add(egui::Shape::convex_polygon(
        vec![
            pt(1., 64.),
            pt(10., 9.),
            pt(15., 3.),
            pt(185., 3.),
            pt(190., 9.),
            pt(199., 64.),
            pt(195., 68.),
            pt(5., 68.),
        ],
        c(192, 173, 147),
        Stroke::NONE,
    ));
    panel(3., 69., 194., 2., 0., c(70, 55, 45));
    panel(19., 9., 63., 9., 2., c(49, 43, 37));
    panel(76., 10., 4., 7., 1., accent);
    p.text(
        pt(22., 13.5),
        egui::Align2::LEFT_CENTER,
        "64 ULTIMATE",
        semibold(8. * s),
        c(231, 216, 184),
    );
    p.circle_filled(pt(176., 13.), 2.1 * s, c(160, 42, 19));
    panel(17., 22., 166., 39., 4., c(39, 33, 29));
    for row in 0..4 {
        let y = 24. + row as f32 * 7.5;
        for col in 0..15 {
            let x = 20. + col as f32 * 9.3;
            panel(x, y, 8., 6., 1., c(82, 72, 63));
            panel(x + 2., y + 2., 3., 1., 0., c(193, 177, 150));
        }
        panel(163., y, 16., 6., 1., c(145, 127, 109));
    }
    panel(48., 54., 83., 5., 1., c(91, 78, 64));
}

#[derive(Clone)]
pub(super) struct Selection {
    pub folders: BTreeSet<String>,
    pub(super) config: bool,
    pub(super) skip_logs: bool,
}
impl Default for Selection {
    fn default() -> Self {
        Self {
            folders: BTreeSet::new(),
            config: false,
            skip_logs: true,
        }
    }
}
fn covers(parent: &str, child: &str) -> bool {
    let p = parent.to_uppercase();
    child
        .to_uppercase()
        .strip_prefix(&p)
        .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}
impl Selection {
    fn partial(&self, path: &str) -> bool {
        self.folders
            .iter()
            .any(|p| covers(path, p) && !covers(p, path))
    }

    pub(super) fn toggle(&mut self, path: String, on: bool) {
        if on && self.folders.iter().any(|p| covers(p, &path)) {
            return;
        }
        self.folders.retain(|p| !covers(&path, p));
        if on {
            self.folders.insert(path);
        }
    }
    fn empty(&self) -> bool {
        self.folders.is_empty() && !self.config
    }
}
#[derive(Default)]
struct FolderStats {
    files: usize,
    size: u64,
    to_save: usize,
}

// Compute totals off the UI thread. A large collection should only have to
// walk the selected paths once, even while scrolling through the preview.
struct Review {
    plan: Plan,
    groups: HashMap<String, FolderStats>,
    counts: [usize; 3],
    bytes: u64,
    total: u64,
    image: bool,
}
impl Review {
    fn new(plan: Plan, folders: BTreeSet<String>) -> Self {
        let mut groups: HashMap<_, _> = folders
            .into_iter()
            .map(|p| (p, FolderStats::default()))
            .collect();
        let mut image = false;
        let mut counts = [0usize; 3];
        let mut bytes = 0u64;
        let mut total = 0u64;
        for (file, change) in plan.files.iter().zip(&plan.changes) {
            let i = match change {
                Change::New => 0,
                Change::Changed => 1,
                Change::Reused => 2,
            };
            counts[i] += 1;
            total = total.saturating_add(file.size);
            if i != 2 {
                bytes = bytes.saturating_add(file.size);
            }
            image |= safety::is_image(Path::new(&file.path));
            let mut path = file.path.as_str();
            while let Some((parent, _)) = path.rsplit_once('/') {
                if let Some(stats) = groups.get_mut(parent) {
                    stats.files += 1;
                    stats.size += file.size;
                    stats.to_save += usize::from(i != 2);
                    break;
                }
                path = parent;
            }
        }
        Self {
            plan,
            groups,
            counts,
            bytes,
            total,
            image,
        }
    }
}

pub(in crate::app) struct Create {
    root: PathBuf,
    target: Option<UltimateTarget>,
    selection: Selection,
    path: String,
    children: Option<Read<store::Folders>>,
    sd_unavailable: bool,
    monitor: store::Monitor,
    review: Option<Read<Review>>,
    error: Option<String>,
}
impl Create {
    pub(super) fn new(root: PathBuf, target: UltimateTarget, selection: Selection) -> Self {
        Self {
            root,
            target: Some(target),
            selection,
            path: "/".into(),
            children: None,
            sd_unavailable: false,
            monitor: Default::default(),
            review: None,
            error: None,
        }
    }

    fn selected_folder(ui: &mut Ui, path: &str, review: Option<&Read<Review>>) -> bool {
        let detail = review
            .and_then(Read::value)
            .and_then(|r| r.groups.get(path))
            .map(|s| layout::count(s.files, "file"));
        let mut keep = true;
        ui.push_id(("selected", path), |ui| {
            egui::Frame::new()
                .fill(BLUE_SOFT())
                .corner_radius(rad(5.))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.set_height(26.);
                        ui.add_space(5.);
                        layout::check(ui, &mut keep, false, true)
                            .on_hover_text(format!("Remove {path} from selection"));
                        icon(ui, Glyph::Folder, YELLOW);
                        let title = path
                            .trim_start_matches('/')
                            .split_once('/')
                            .map_or(path, |(_, child)| child);
                        let reserve = if detail.is_some() { 58. } else { 4. };
                        ui.add_sized(
                            vec2((ui.available_width() - reserve).max(35.), 23.),
                            egui::Label::new(title).halign(Align::Min).truncate(),
                        )
                        .on_hover_text(path);
                        if let Some(label) = detail {
                            ui.small(label);
                        }
                    });
                });
        });
        keep
    }
    fn folders(&mut self, ui: &mut Ui, targets: &[UltimateTarget]) {
        layout::section(ui, Glyph::Microchip, "SOURCE ULTIMATE");
        if ui.ctx().content_rect().height() >= 720.
            && let Some(t) = &self.target
        {
            computer(ui, t);
        }
        if device_picker(ui, "Connected device", &mut self.target, targets, false) {
            self.sd_unavailable = false;
            self.path = "/".into();
            self.selection = Selection::default();
            self.children = None;
            self.review = None;
            self.error = None;
        }
        let Some(t) = &self.target else { return };
        let Ok(device) = active(t, targets) else {
            return;
        };
        ui.separator();
        let path = self.path.clone();
        let mut next = None;
        ui.horizontal(|ui| {
            if path != "/" && icon_btn(ui, Glyph::ArrowUp, TEXT_SOFT(), "Parent folder").clicked() {
                let p = path.rsplit_once('/').unwrap().0;
                next = Some(if p.is_empty() { "/".into() } else { p.into() });
            }
            let label = if path == "/" { "Storage" } else { &path };
            ui.add_sized(
                vec2((ui.available_width() - 44.).max(60.), 25.),
                egui::Label::new(RichText::new(label).strong())
                    .truncate()
                    .halign(Align::Min),
            )
            .on_hover_text(label);
            if icon_btn(ui, Glyph::Refresh, TEXT_SOFT(), "Refresh folders").clicked() {
                next = Some(path.clone());
                self.review = None;
            }
        });
        let read = self
            .children
            .get_or_insert_with(|| Read::start(move |cancel| device.folder_choices(&path, cancel)));
        read.poll(ui.ctx());
        read.message(ui, "Reading folders…");
        if let Some(listing) = read.value() {
            if self.path == "/" {
                self.sd_unavailable = listing.sd_unavailable;
            }
            let names = &listing.names;
            if listing.sd_unavailable {
                ui.colored_label(YELLOW, if self.selection.folders.iter().any(|p| covers("/SD", p)) {
                    "SD unavailable (FTP 451). Check the card and refresh, or remove SD from Included."
                } else {
                    "SD unavailable (FTP 451). The slot may be empty. Insert or check the card, then refresh."
                });
            }
            if names.is_empty() {
                ui.small("No available subfolders here.");
            }
            let h = (ui.ctx().content_rect().height() * 0.25).clamp(95., 245.);
            // Keep subfolders virtualized. At the root, also show the selected
            // descendants under each storage device without another FTP listing.
            let mut tree = Vec::new();
            if self.path == "/" {
                for name in names {
                    tree.push((name, None));
                    let root = format!("/{name}");
                    for path in &self.selection.folders {
                        if covers(&root, path) && !covers(path, &root) {
                            tree.push((name, Some(path.clone())));
                        }
                    }
                }
            }
            let rows = if tree.is_empty() {
                names.len()
            } else {
                tree.len()
            };
            egui::ScrollArea::vertical()
                .id_salt(("backup-tree", &self.path))
                .auto_shrink([false, true])
                .max_height(h)
                .show_rows(ui, 26., rows, |ui, range| {
                    for index in range {
                        let (name, chosen) = if tree.is_empty() {
                            (&names[index], None)
                        } else {
                            (tree[index].0, tree[index].1.as_deref())
                        };
                        if let Some(path) = chosen {
                            if !Self::selected_folder(ui, path, self.review.as_ref()) {
                                self.selection.toggle(path.to_owned(), false);
                                self.review = None;
                            }
                            continue;
                        }
                        if listing.sd_unavailable && name == "SD" {
                            ui.add_enabled_ui(false, |ui| {
                                ui.horizontal(|ui| {
                                    icon(ui, Glyph::Drive, TEXT_SOFT());
                                    ui.label("SD · Unavailable");
                                });
                            });
                            continue;
                        }
                        let path = format!("{}/{name}", self.path.trim_end_matches('/'));
                        let parent = self.selection.folders.iter().any(|p| covers(p, &self.path));
                        let mut on = parent || self.selection.folders.contains(&path);
                        let partial = !on && self.selection.partial(&path);
                        ui.push_id(&path, |ui| {
                            ui.horizontal(|ui| {
                                if layout::check(ui, &mut on, partial, !parent)
                                    .on_hover_text(format!("Include {path} and all subfolders"))
                                    .on_disabled_hover_text("Already included by its parent.")
                                    .changed()
                                {
                                    self.selection.toggle(path.clone(), on);
                                    self.review = None;
                                }
                                icon(
                                    ui,
                                    if self.path == "/" {
                                        Glyph::Drive
                                    } else {
                                        Glyph::Folder
                                    },
                                    YELLOW,
                                );
                                let width = (ui.available_width()
                                    - if partial { 90. } else { 40. })
                                .max(44.);
                                let row = ui
                                    .add_sized(
                                        vec2(width, 24.),
                                        egui::Button::new(name).truncate().frame(false),
                                    )
                                    .on_hover_text(format!("Browse {path}"));
                                if partial {
                                    ui.colored_label(BLUE(), RichText::new("Partial").size(11.))
                                        .on_hover_text(
                                            "Some subfolders are included. Check to include all.",
                                        );
                                }
                                if row.clicked()
                                    || icon_btn(ui, Glyph::ChevronRight, TEXT_SOFT(), "Browse…")
                                        .clicked()
                                {
                                    next = Some(path.clone());
                                }
                            });
                        });
                    }
                });
        }
        if let Some(path) = next {
            self.path = path;
            self.children = None;
            ui.ctx().request_repaint();
        }
        ui.small("Check a folder to include it. Click its name to browse.");
        layout::section(ui, Glyph::Gear, "DEVICE SETTINGS");
        if layout::option(ui, &mut self.selection.config, "Configuration profile")
            .on_hover_text(
                "Save a separate configuration JSON. Network and sensitive settings are excluded.",
            )
            .changed()
        {
            self.review = None;
        }
        egui::CollapsingHeader::new("Exclusions").show(ui, |ui| {
            if layout::option(ui,&mut self.selection.skip_logs,"Skip log files (*.log)").changed() {
                self.review = None;
            }
            ui.small("Known credential files and connection details are excluded. Check your own files for private data.");
        });
        ui.small(if self.selection.skip_logs {
            "Logs, known credentials and connection details excluded."
        } else {
            "Known credentials and connection details excluded."
        });
    }

    fn summary(ui: &mut Ui, review: &Review) {
        let plan = &review.plan;
        let (counts, bytes, total) = (review.counts, review.bytes, review.total);
        chunk().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("This backup");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.small(format!("{} total", format_size(total)));
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format_size(bytes))
                        .font(semibold(18.))
                        .color(TEXT()),
                );
                ui.label("to save on PC");
            });
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
            let mut x = rect.left();
            ui.horizontal_wrapped(|ui| {
                for (i, (label, color)) in [
                    ("new", identity::ink(Color32::from_rgb(97, 167, 245))),
                    ("changed", ORANGE),
                    ("reusable", TEAL),
                ]
                .into_iter()
                .enumerate()
                {
                    let w = rect.width() * counts[i] as f32 / plan.files.len().max(1) as f32;
                    if w > 0. {
                        ui.painter().rect_filled(
                            Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height())),
                            0.,
                            color,
                        );
                        x += w;
                    }
                    ui.colored_label(color, format!("{} {label}", counts[i]));
                }
            });
        });
    }
    fn details(ui: &mut Ui, plan: &Plan) {
        egui::CollapsingHeader::new(format!("Reviewed files · {}", plan.files.len())).show(
            ui,
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("reviewed-files")
                    .max_height(150.)
                    .auto_shrink([false, true])
                    .show_rows(ui, 25., plan.files.len(), |ui, range| {
                        for i in range {
                            let f = &plan.files[i];
                            let (status, color) = match plan.changes[i] {
                                Change::New => ("New", BLUE()),
                                Change::Changed => ("Changed", ORANGE),
                                Change::Reused => ("Reused", TEAL),
                            };
                            row(
                                ui,
                                Glyph::Document,
                                &f.path,
                                &format!("{} · {status}", format_size(f.size)),
                                color,
                            );
                        }
                    });
            },
        );
        if !plan.skipped.is_empty() {
            egui::CollapsingHeader::new(
                RichText::new(format!("Excluded · {}", plan.skipped.len())).color(YELLOW),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("backup-skipped")
                    .max_height(115.)
                    .show_rows(ui, 22., plan.skipped.len(), |ui, range| {
                        for p in &plan.skipped[range] {
                            ui.add(egui::Label::new(p).truncate()).on_hover_text(p);
                        }
                    });
            });
        }
    }

    fn review(&mut self, ui: &mut Ui, app: &mut MonkeyCommanderApp) -> bool {
        let sub = self.review.as_ref().and_then(Read::value).map_or_else(
            || "Selected folders and settings".to_owned(),
            |r| {
                r.plan.previous.as_deref().map_or_else(
                    || "First backup here".into(),
                    |date| format!("Changes since {}", backup_date(date)),
                )
            },
        );
        let source = self.target.as_ref().map_or("", |t| t.name.as_str());
        layout::heading(
            ui,
            Glyph::Download,
            "Back up to PC",
            &format!("{sub} · {source}"),
        );
        match local_folder(ui, &mut self.root, "Backup location on This PC") {
            Ok(true) => {
                app.remember_backup_root(&self.root);
                self.review = None;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
            _ => {}
        }
        let checked = self.review.as_ref().and_then(Read::value);
        if let Some(r) = checked {
            Self::summary(ui, r);
        }
        ui.horizontal(|ui| {
            ui.strong("Included");
            if let Some(r) = checked {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.small(layout::count(r.plan.files.len(), "file"));
                });
            }
        });
        let mut remove = None;
        if !self.selection.empty() {
            layout::list().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.;
                egui::ScrollArea::vertical()
                    .id_salt("included")
                    .max_height(205.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for p in &self.selection.folders {
                            layout::item(ui, false, |ui| {
                                icon(ui, Glyph::Folder, YELLOW);
                                let stats = checked.and_then(|r| r.groups.get(p));
                                let detail = stats.map_or_else(
                                    || "Includes subfolders".to_owned(),
                                    |s| {
                                        format!(
                                            "{} · {}",
                                            layout::count(s.files, "file"),
                                            format_size(s.size)
                                        )
                                    },
                                );
                                layout::lines(
                                    ui,
                                    p,
                                    &detail,
                                    p,
                                    if stats.is_some() { 159. } else { 38. },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icon_btn(
                                        ui,
                                        Glyph::Minus,
                                        TEXT_SOFT(),
                                        "Remove from selection",
                                    )
                                    .clicked()
                                    {
                                        remove = Some(p.clone());
                                    }
                                    if let Some(s) = stats {
                                        let (text, ink, g) = if s.files == 0 {
                                            ("Empty".into(), TEXT_SOFT(), Glyph::Folder)
                                        } else if s.to_save == 0 {
                                            ("Unchanged".into(), TEAL, Glyph::Check)
                                        } else {
                                            (format!("{} to save", s.to_save), BLUE(), Glyph::Copy)
                                        };
                                        ui.label(
                                            RichText::new(text).font(semibold(12.)).color(ink),
                                        );
                                        icon(ui, g, ink);
                                    }
                                });
                            });
                        }
                        if self.selection.config {
                            layout::item(ui, false, |ui| {
                                icon(ui, Glyph::Gear, BLUE());
                                let cfg = checked.and_then(|r| {
                                    r.plan
                                        .files
                                        .iter()
                                        .zip(&r.plan.changes)
                                        .find(|(f, _)| f.config)
                                });
                                let (detail, status) = match cfg {
                                    Some((file, change)) => (
                                        format!("Separate JSON · {}", format_size(file.size)),
                                        if matches!(change, Change::Reused) {
                                            "Unchanged"
                                        } else {
                                            "Save JSON"
                                        },
                                    ),
                                    None => ("Saved separately as JSON".into(), "JSON"),
                                };
                                layout::lines(
                                    ui,
                                    "Configuration profile",
                                    &detail,
                                    "Configuration profile",
                                    129.,
                                );
                                layout::state(ui, Glyph::Gear, TEAL, status);
                            });
                        }
                    });
            });
        }
        if let Some(r) = checked {
            Self::details(ui, &r.plan);
        }
        if let Some(p) = remove {
            self.selection.toggle(p, false);
            self.review = None;
        }
        if self.selection.empty() {
            ui.small(
                "Choose folders on the SD card or USB storage, or select a configuration profile.",
            );
        }
        if let Some(read) = &mut self.review {
            if read.worker.is_some() {
                progress(ui, &self.monitor.current());
            } else if let Some(Err(e)) = &read.result {
                ui.add(
                    egui::Label::new(RichText::new(e).color(YELLOW))
                        .wrap()
                        .selectable(true),
                );
                if let Some((folder, name)) = self.monitor.current().location
                    && ui.button("Show in folder").clicked()
                {
                    if monkey_commander_domain::remote::is_remote(&folder)
                        && !self
                            .target
                            .as_ref()
                            .is_some_and(|t| active(t, &app.ultimate_sessions).is_ok())
                    {
                        self.error =
                            Some("Reconnect the original Ultimate to show this folder.".into());
                    } else {
                        app.show_in_folder(folder, name);
                        return false;
                    }
                }
            }
        }
        if let Some(e) = &self.error {
            ui.colored_label(YELLOW, e);
        }
        if read_only() {
            storage_hint(ui);
        }
        if self.review.is_none() {
            ui.small("Back up & verify scans automatically. Use Check files first if you want to preview the changes.");
        }
        layout::notice(
            ui,
            Glyph::Check,
            TEAL,
            "Only reads the Ultimate. Verified files can be reused. Earlier backups keep their original contents, even for files removed from the device.",
        );
        true
    }

    pub(super) fn show(&mut self, ui: &mut Ui, app: &mut MonkeyCommanderApp) -> bool {
        // Both columns must see the same completed scan on the first repaint.
        if let Some(read) = &mut self.review {
            read.poll(ui.ctx());
        }
        let locked = self.target.as_ref().is_some_and(|t| t.client.protected());
        layout::trail(
            ui,
            Glyph::Microchip,
            &["C64", "Back up to PC"],
            Some(locked),
        );
        let max = (ui.ctx().content_rect().height() - 183.).clamp(165., 660.);
        let mut keep = true;
        layout::columns(ui, "backup-layout", max, |ui, rail| {
            if rail {
                self.folders(ui, &app.ultimate_sessions);
            } else {
                keep = self.review(ui, app);
            }
        });
        let target = self
            .target
            .as_ref()
            .and_then(|t| active(t, &app.ultimate_sessions).ok());
        let running = self.review.as_ref().is_some_and(|r| r.worker.is_some());
        let sd_blocked =
            self.sd_unavailable && self.selection.folders.iter().any(|p| covers("/SD", p));
        let available = target.is_some() && !self.selection.empty() && !read_only() && !sd_blocked;
        let protected_image = safety::mode() == safety::Mode::Images
            && self
                .review
                .as_ref()
                .and_then(Read::value)
                .is_some_and(|r| safety::is_image(&self.root) || r.image);
        if protected_image {
            ui.colored_label(YELLOW, "Protect disk images blocks this selection. Protect Ultimate permits backups to the PC.");
        }
        let ready = available && !running && !protected_image && self.error.is_none();
        layout::footer(ui, "SHA-256 required", |ui| {
            if primary(ui, "Back up & verify", ready)
                && let Some(device) = target.clone()
            {
                // Keep a successful preview as the exact baseline the user saw.
                // Missing or failed previews require a fresh scan in the queue.
                let plan = self
                    .review
                    .take()
                    .and_then(|mut r| r.result.take()?.ok())
                    .map(|r| r.plan);
                app.enqueue_backup(self.root.clone(), device, self.selection.clone(), plan);
                keep = false;
            }
            if running {
                if ui.button("Stop check").clicked() {
                    self.review = None;
                }
            } else if ui
                .add_enabled(available, egui::Button::new("Check files"))
                .on_hover_text("Optional preview. Scan the selection without creating a backup.")
                .clicked()
                && let Some(device) = target.clone()
            {
                let root = self.root.clone();
                let selection = self.selection.clone();
                self.error = None;
                self.monitor = device.monitor.clone();
                self.review = Some(Read::start(move |cancel| {
                    let plan = store::plan(
                        device,
                        root,
                        selection.folders.iter().cloned().collect(),
                        selection.config,
                        selection.skip_logs,
                        cancel,
                    )?;
                    Ok(Review::new(plan, selection.folders))
                }));
                ui.ctx().request_repaint();
            }
            if ui.button("Cancel").clicked() {
                keep = false;
            }
        });
        keep
    }
}
