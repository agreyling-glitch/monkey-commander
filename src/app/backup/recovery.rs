//! Restore selection is tied to one manifest, one specific login and the exact
//! comparison. Every change of source or target invalidates the previous review.
use super::*;
type History = (Vec<Arc<Snapshot>>, usize);
struct Comparison {
    device: Option<Device>,
    states: Vec<Status>,
}
#[derive(PartialEq, Eq)]
enum Page {
    Files,
    Test,
    Confirm,
}
pub(in crate::app) struct Recovery {
    root: PathBuf,
    preferred: Option<PathBuf>,
    history: Read<History>,
    current: Option<Arc<Snapshot>>,
    target: Option<UltimateTarget>,
    comparison: Option<Read<Comparison>>,
    group: String,
    folders: Vec<String>,
    visible: Vec<usize>,
    selected: BTreeSet<usize>,
    test_folder: PathBuf,
    approved: bool,
    go_backup: bool,
    page: Page,
    error: Option<String>,
}
fn history(root: PathBuf) -> Read<History> {
    Read::start(move |_| {
        store::list_checked(&root)
            .map(|(items, skipped)| (items.into_iter().map(Arc::new).collect(), skipped))
    })
}
fn folder(e: &store::Entry) -> &str {
    if e.config {
        "Configuration profile"
    } else {
        e.path.rsplit_once('/').map_or("/", |(p, _)| p)
    }
}
fn status(s: &Status) -> (&'static str, Color32) {
    match s {
        Status::Missing => ("Missing", identity::ink(Color32::from_rgb(97, 167, 245))),
        Status::Different(_) => ("Different", ORANGE),
        Status::Identical => ("Identical", TEAL),
        Status::Uncertain => ("Uncertain", YELLOW),
        Status::Blocked(_) => ("Blocked", RED),
    }
}
fn status_icon(state: &Status) -> Glyph {
    match state {
        Status::Missing => Glyph::Plus,
        Status::Different(_) => Glyph::Columns,
        Status::Identical => Glyph::Check,
        Status::Uncertain => Glyph::Question,
        Status::Blocked(_) => Glyph::StopPlayback,
    }
}
fn selectable(state: &Status) -> bool {
    matches!(state, Status::Missing | Status::Different(_))
}
pub(super) fn needs_confirmation(original: &str, target: &str, replacing: usize) -> bool {
    target != original || replacing > 0
}
pub(super) fn initial_selection(visible: &[usize], states: Option<&[Status]>) -> BTreeSet<usize> {
    visible
        .iter()
        .copied()
        .filter(|&i| states.is_none_or(|s| matches!(s.get(i), Some(Status::Missing))))
        .collect()
}
impl Recovery {
    pub(super) fn new(
        root: PathBuf,
        target: Option<UltimateTarget>,
        preferred: Option<PathBuf>,
    ) -> Self {
        Self {
            history: history(root.clone()),
            root,
            target,
            preferred,
            current: None,
            comparison: None,
            group: String::new(),
            folders: vec![],
            visible: vec![],
            selected: Default::default(),
            test_folder: config::home(),
            approved: false,
            go_backup: false,
            page: Page::Files,
            error: None,
        }
    }
    fn change(&mut self, snapshot: Arc<Snapshot>) {
        self.folders = snapshot
            .files
            .iter()
            .map(|f| folder(f).to_string())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        self.group.clear();
        self.visible = (0..snapshot.files.len()).collect();
        self.current = Some(snapshot);
        self.comparison = None;
        self.approved = false;
        self.selected.clear();
        self.error = None;
    }
    fn refresh(&mut self, root: PathBuf) {
        self.preferred = self
            .current
            .as_ref()
            .filter(|_| root == self.root)
            .map(|s| s.path.clone());
        self.history = history(root.clone());
        self.root = root;
        self.current = None;
        self.comparison = None;
        self.selected.clear();
        self.error = None;
        self.approved = false;
    }
    fn compare(&mut self, resolve: bool, targets: &[UltimateTarget]) {
        self.approved = false;
        self.error = None;
        let Some(snapshot) = self.current.clone() else {
            return;
        };
        let target = self.target.as_ref().map(|t| active(t, targets)).transpose();
        self.comparison = Some(Read::start(move |cancel| {
            let device = target?;
            let states = if let Some(t) = &device {
                let result = restore::compare(&snapshot, t, resolve, cancel)?;
                if result.len() != snapshot.files.len() {
                    return Err("Incomplete comparison. Refresh and try again.".into());
                }
                result
            } else {
                snapshot.verify(cancel)?;
                vec![]
            };
            Ok(Comparison { device, states })
        }));
    }
    fn result(&self) -> Option<&Comparison> {
        self.comparison.as_ref()?.value()
    }
    fn states(&self) -> Option<&[Status]> {
        let review = self.result()?;
        review.device.as_ref().map(|_| review.states.as_slice())
    }
    fn sidebar(&mut self, ui: &mut Ui) {
        layout::section(ui, Glyph::Desktop, "BACKUPS ON THIS PC");
        let mut root = self.root.clone();
        match local_folder(ui, &mut root, "Location") {
            Ok(true) => {
                self.refresh(root);
            }
            Err(e) => self.error = Some(e),
            _ => {}
        }
        ui.horizontal(|ui| {
            ui.strong("Dated backups");
            if icon_btn(ui, Glyph::Refresh, TEXT_SOFT(), "Reload backup list").clicked() {
                self.refresh(self.root.clone());
            }
        });
        self.history.poll(ui.ctx());
        self.history.message(ui, "Reading manifests…");
        let Some((items, invalid)) = self.history.value() else {
            return;
        };
        if *invalid > 0 {
            ui.colored_label(YELLOW, format!("{invalid} invalid manifests excluded."));
        }
        if items.is_empty() {
            ui.label("No backups found. Choose the folder containing snapshots and objects.");
            return;
        }
        let mut pick = None;
        if self.current.is_none() {
            pick = if let Some(path) = self.preferred.take() {
                let selected = items.iter().find(|s| s.path == path).cloned();
                if selected.is_none() {
                    self.error = Some(
                        "The requested backup is missing or invalid. Select a valid backup.".into(),
                    );
                }
                selected
            } else if self.error.is_none() {
                items.first().cloned()
            } else {
                None
            };
        }
        let max = (ui.ctx().content_rect().height() * 0.28).clamp(110., 260.);
        egui::ScrollArea::vertical()
            .id_salt("dated-backups")
            .auto_shrink([false, true])
            .max_height(max)
            .show(ui, |ui| {
                for snapshot in items {
                    let active = self
                        .current
                        .as_ref()
                        .is_some_and(|s| s.path == snapshot.path);
                    let prefix = if snapshot.rollback {
                        "Rollback · "
                    } else {
                        ""
                    };
                    let date = backup_date(&snapshot.date);
                    let device = format!("{prefix}{}", snapshot.device);
                    // A single truncated button elides everything after the first newline.
                    // Give the local timestamp its own line even at the narrowest sidebar width.
                    let button = ui.add_sized(
                        vec2(ui.available_width(), 50.),
                        egui::Button::selectable(active, ""),
                    );
                    let mut r = button.rect.shrink2(vec2(8., 5.));
                    if active {
                        ui.painter().rect_filled(
                            Rect::from_min_size(button.rect.min, vec2(3., button.rect.height())),
                            rad(2.),
                            BLUE(),
                        );
                    }
                    if r.width() >= 201. {
                        icons::glyph(
                            ui.painter(),
                            Rect::from_center_size(r.left_center() + vec2(8., 0.), vec2(15., 15.)),
                            Glyph::Archive,
                            if active { BLUE() } else { TEXT_SOFT() },
                        );
                        r.min.x += 21.;
                    }
                    let ink = if active { BLUE() } else { TEXT() };
                    ui.painter()
                        .text(r.min, Align2::LEFT_TOP, &date, semibold(12.), ink);
                    if active {
                        icons::glyph(
                            ui.painter(),
                            Rect::from_min_size(r.right_top() - vec2(14., 0.), vec2(14., 14.)),
                            Glyph::Check,
                            ink,
                        );
                    }
                    let mut line = egui::text::LayoutJob::simple_singleline(
                        device.clone(),
                        regular(12.),
                        if snapshot.rollback {
                            YELLOW
                        } else {
                            TEXT_SOFT()
                        },
                    );
                    line.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
                    let galley = ui.painter().layout_job(line);
                    ui.painter()
                        .galley(r.min + vec2(0., 22.), galley, TEXT_SOFT());
                    button.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Button,
                            true,
                            active,
                            format!("{date} · {device}"),
                        )
                    });
                    if button
                        .on_hover_text(format!(
                            "{date}\n{device}\n{}\n{}\n{}",
                            snapshot.date,
                            snapshot.id,
                            snapshot.path.display()
                        ))
                        .clicked()
                        && !active
                    {
                        pick = Some(snapshot.clone());
                    }
                }
            });
        if let Some(snapshot) = pick {
            self.change(snapshot);
        }
        let Some(current) = &self.current else { return };
        ui.separator();
        ui.small(format!(
            "{} · {}",
            layout::count(current.files.len(), "file"),
            format_size(
                current
                    .files
                    .iter()
                    .map(|f| f.size)
                    .fold(0, u64::saturating_add)
            )
        ));
        ui.label("Inside this backup");
        let prev = self.group.clone();
        let label = if self.group.is_empty() {
            "All files"
        } else {
            &self.group
        };
        egui::ComboBox::from_id_salt("restore-location")
            .width(ui.available_width())
            .truncate()
            .selected_text(label.to_string())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.group, String::new(), "All files");
                for group in &self.folders {
                    ui.selectable_value(&mut self.group, group.clone(), group);
                }
            });
        if self.group != prev {
            self.visible = current
                .files
                .iter()
                .enumerate()
                .filter_map(|(i, f)| {
                    (self.group.is_empty() || folder(f) == self.group).then_some(i)
                })
                .collect();
            self.selected = initial_selection(&self.visible, self.states());
            self.approved = false;
        }
        if self.result().is_some() {
            ui.colored_label(TEAL, "Backup verified · SHA-256");
        }
        ui.small(format!("Original device · {}", current.device))
            .on_hover_text(&current.id);
        if self.target.is_some() && ui.link("Back up to PC").clicked() {
            self.go_backup = true;
        }
    }

    fn files(&mut self, ui: &mut Ui, targets: &[UltimateTarget]) {
        let sub = self.current.as_ref().map_or_else(
            || "Verify on this PC or compare with a connected Ultimate".into(),
            |s| {
                format!(
                    "{} · {} · {}",
                    backup_date(&s.date),
                    s.device,
                    if self.group.is_empty() {
                        "All files"
                    } else {
                        &self.group
                    }
                )
            },
        );
        layout::heading(ui, Glyph::Archive, "Preview restore", &sub);
        if device_picker(ui, "Compare with", &mut self.target, targets, true) {
            self.comparison = None;
            self.selected.clear();
            self.approved = false;
        }
        let Some(snapshot) = self.current.clone() else {
            ui.small("Choose a backup to check its contents. You can test a restore offline.");
            return;
        };
        if self.comparison.is_none() {
            self.compare(false, targets);
        }
        if let Some(check) = &mut self.comparison {
            let pending = check.result.is_none();
            check.poll(ui.ctx());
            check.message(ui, "Verifying backup and checking files…");
            if pending && check.value().is_some() {
                self.selected = initial_selection(&self.visible, self.states());
            }
        }
        if self.result().is_none() {
            if self.comparison.as_ref().is_some_and(|c| c.worker.is_none())
                && ui.button("Check again").clicked()
            {
                self.compare(false, targets);
            }
            return;
        }
        let local = self.target.is_none();
        let mut resolve = false;
        ui.horizontal_wrapped(|ui| {
ui.strong(if local { "Files in backup" } else { "Destination comparison" });
ui.with_layout(Layout::right_to_left(Align::Center).with_main_wrap(true), |ui|{
            if icon_btn(ui, Glyph::Refresh, TEXT_SOFT(), "Repeat comparison").clicked() {
                resolve = true;
            }
            if self.states().is_some_and(|s| s.contains(&Status::Uncertain)) {
                resolve |= ui.button("Check hashes")
                    .on_hover_text("Read the destination files and compare SHA-256 hashes. Review your selection again.")
                    .clicked();
            }
});
        });
        if resolve {
            self.compare(true, targets);
            ui.ctx().request_repaint();
            return;
        }
        let comparison = self.comparison.as_ref().unwrap().value().unwrap();
        let states = &comparison.states;
        let choices = || {
            self.visible
                .iter()
                .copied()
                .filter(|&i| local || selectable(&states[i]))
                .collect::<BTreeSet<_>>()
        };
        ui.horizontal_wrapped(|ui| {
            if ui
                .link(if local {
                    "Select all"
                } else {
                    "Select available"
                })
                .clicked()
            {
                self.selected = choices();
            }
            if !local && ui.link("Missing only").clicked() {
                self.selected = initial_selection(&self.visible, Some(states));
            }
            if ui.link("Clear").clicked() {
                self.selected.clear();
            }
        });
        let height = (ui.ctx().content_rect().height() - 465.).clamp(104., 295.);
        layout::list().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt(("recovery-rows", &snapshot.path, &self.group))
                .max_height(height)
                .auto_shrink([false, true])
                .show_rows(ui, 50., self.visible.len(), |ui, range| {
                    for &i in &self.visible[range] {
                        let entry = &snapshot.files[i];
                        let can = local || selectable(&states[i]);
                        let mut checked = self.selected.contains(&i);
                        let (text, ink) = if local {
                            ("PC test", TEAL)
                        } else {
                            status(&states[i])
                        };
                        let detail = match states.get(i) {
                            Some(Status::Blocked(why)) => why.clone(),
                            Some(Status::Uncertain) => {
                                "Same size · Check hashes before selecting".into()
                            }
                            _ => format!("{} · {}", format_size(entry.size), folder(entry)),
                        };
                        ui.push_id(i, |ui| {
                            layout::item(ui, checked, |ui| {
                                if layout::check(ui, &mut checked, false, can)
                                    .on_hover_text(&entry.path)
                                    .on_disabled_hover_text(&detail)
                                    .changed()
                                {
                                    if checked {
                                        self.selected.insert(i);
                                    } else {
                                        self.selected.remove(&i);
                                    }
                                }
                                icon(
                                    ui,
                                    if entry.config {
                                        Glyph::Gear
                                    } else {
                                        layout::file_icon(&entry.path)
                                    },
                                    identity::ink(Color32::from_rgb(108, 171, 241)),
                                );
                                layout::lines(
                                    ui,
                                    entry.path.rsplit('/').next().unwrap_or(&entry.path),
                                    &detail,
                                    &entry.path,
                                    123.,
                                );
                                layout::state(
                                    ui,
                                    if local {
                                        Glyph::Desktop
                                    } else {
                                        status_icon(&states[i])
                                    },
                                    ink,
                                    text,
                                );
                            });
                        });
                    }
                });
        });
        let bytes = self
            .selected
            .iter()
            .map(|&i| snapshot.files[i].size)
            .fold(0, u64::saturating_add);
        ui.small(format!(
            "{} selected · {}",
            self.selected.len(),
            format_size(bytes)
        ));
        if let Some(device) = &comparison.device {
            if device.id != snapshot.id {
                ui.colored_label(
                    YELLOW,
                    format!(
                        "This backup belongs to {}. Confirm {} separately before restoring.",
                        snapshot.device, device.name
                    ),
                );
            }
            if let Err(e) = self.allow(targets, false) {
                ui.colored_label(YELLOW, e);
            } else {
                layout::notice(
                    ui,
                    Glyph::Check,
                    BLUE(),
                    "Test on the PC first. Only selected files will be written. Replacements require a verified rollback copy. Choose This PC to test blocked files.",
                );
            }
        } else if let Err(e) = self.allow(targets, true) {
            ui.colored_label(YELLOW, e);
        } else {
            layout::notice(
                ui,
                Glyph::Desktop,
                TEAL,
                "A PC test writes to a new folder. Configuration profiles can be recovered here and reviewed in Configuration.",
            );
        }
    }

    fn allow(&self, targets: &[UltimateTarget], test: bool) -> Result<(), String> {
        let Some(snapshot) = &self.current else {
            return Err("Select a backup.".into());
        };
        let review = self.result().ok_or("Wait for verification.")?;
        if read_only() {
            return Err("Read only blocks writes, including PC tests.".into());
        }
        // Classify the selection once for UI gating. The worker checks every
        // actual destination again, including immediately before publication.
        let image = safety::mode() == safety::Mode::Images
            && self
                .selected
                .iter()
                .any(|&i| safety::is_image(Path::new(&snapshot.files[i].path)));
        if test {
            if image {
                return Err("Protect disk images blocks PC tests of disk images.".into());
            }
            return safety::check_file(&self.test_folder, false);
        }
        let device = review
            .device
            .as_ref()
            .ok_or("Select a connected Ultimate.")?;
        let target = self.target.as_ref().ok_or("Reconnect the Ultimate.")?;
        let now = active(target, targets)?;
        if now.id != device.id || !Arc::ptr_eq(&now.client, &device.client) {
            return Err("Device identity changed. Repeat the comparison.".into());
        }
        let mut replacing = false;
        for &i in &self.selected {
            let status = &review.states[i];
            if !selectable(status) {
                return Err("Select only missing or different files.".into());
            }
            replacing |= matches!(status, Status::Different(_));
        }
        device.client.check_storage(image, !replacing)
    }

    fn confirm(&mut self, ui: &mut Ui, app: &mut MonkeyCommanderApp) -> bool {
        let test = self.page == Page::Test;
        let Some(snapshot) = self.current.clone() else {
            return false;
        };
        let states = self
            .comparison
            .as_ref()
            .and_then(Read::value)
            .map_or(&[][..], |r| r.states.as_slice());
        let replacing = self
            .selected
            .iter()
            .filter(|&&i| matches!(states.get(i), Some(Status::Different(_))))
            .count();
        let dest = self.result().and_then(|r| r.device.clone());
        let needed = !test
            && dest
                .as_ref()
                .is_some_and(|d| needs_confirmation(&snapshot.id, &d.id, replacing));
        let label = if test {
            "Test restore to folder"
        } else if snapshot.rollback {
            "Review rollback"
        } else {
            "Review restore"
        };
        layout::trail(
            ui,
            Glyph::Archive,
            &["C64", "Restore from PC", "Review"],
            Some(self.target.as_ref().is_some_and(|t| t.client.protected())),
        );
        let h = (ui.ctx().content_rect().height() - 182.).clamp(175., 586.);
        layout::columns(ui, "confirm-backup", h, |ui, rail| {
            if rail {
                layout::section(ui, Glyph::Desktop, "BACKUPS ON THIS PC");
                ui.strong(backup_date(&snapshot.date));
                ui.label(&snapshot.device);
                ui.colored_label(TEAL, "Backup verified · SHA-256");
                ui.add(egui::Label::new(snapshot.root().display().to_string()).wrap());
                ui.separator();
                ui.small("Inside this backup");
                ui.label(if self.group.is_empty() {
                    "All files"
                } else {
                    &self.group
                });
                ui.small(format!(
                    "{} in backup",
                    layout::count(snapshot.files.len(), "file")
                ));
                ui.separator();
                ui.small(format!("Original device · {}", snapshot.device))
                    .on_hover_text(&snapshot.id);
                return;
            }
            let name = if test {
                "This PC"
            } else {
                dest.as_ref().map_or("", |d| d.name.as_str())
            };
            layout::heading(
                ui,
                if test { Glyph::Desktop } else { Glyph::Archive },
                label,
                &format!(
                    "{} · {} → {name}",
                    backup_date(&snapshot.date),
                    snapshot.device
                ),
            );
            if test {
                match local_folder(ui, &mut self.test_folder, "Parent folder on This PC") {
                    Ok(true) => self.error = None,
                    Err(e) => self.error = Some(e),
                    _ => {}
                }
                ui.small("Extract into a new Test restore folder and verify each file on this PC. No device writes.");
            } else if let Some(t) = &dest {
                chunk().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    layout::section(ui, Glyph::Check, "VERIFIED DESTINATION");
                    ui.horizontal(|ui| {
                        icon(ui, Glyph::Microchip, TEAL);
                        ui.colored_label(TEAL, format!("{} · {}", t.name, t.site.host));
                    });
                    ui.small(format!("Verified ID · {}", t.id));
                    let path = if self.group.is_empty() {
                        "Original paths shown below"
                    } else {
                        &self.group
                    };
                    ui.horizontal(|ui| {
                        icon(ui, Glyph::Folder, YELLOW);
                        ui.label(path);
                    });
                });
                if t.id != snapshot.id {
                    ui.colored_label(
                        YELLOW,
                        "Different Ultimate · Check the device and destination paths.",
                    );
                }
            }
            ui.separator();
            let items: Vec<_> = self.selected.iter().copied().collect();
            let bytes = items
                .iter()
                .map(|&i| snapshot.files[i].size)
                .fold(0, u64::saturating_add);
            ui.horizontal_wrapped(|ui| {
                ui.strong("Only these files");
                ui.small(format!("{} selected · {}", items.len(), format_size(bytes)));
            });
            layout::list().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.;
                egui::ScrollArea::vertical()
                    .id_salt("restore-confirm-files")
                    .max_height(202.)
                    .auto_shrink([false, true])
                    .show_rows(ui, 50., items.len(), |ui, range| {
                        for &i in &items[range] {
                            let f = &snapshot.files[i];
                            let (verb, color) = if test {
                                ("Test", TEAL)
                            } else {
                                status(&states[i])
                            };
                            layout::item(ui, false, |ui| {
                                icon(ui, layout::file_icon(&f.path), BLUE());
                                layout::lines(ui, &f.path, &format_size(f.size), &f.path, 130.);
                                layout::state(
                                    ui,
                                    if test {
                                        Glyph::Desktop
                                    } else {
                                        status_icon(&states[i])
                                    },
                                    color,
                                    verb,
                                );
                            });
                        }
                    });
            });
            if !test {
                if replacing > 0 {
                    let noun = if replacing == 1 {
                        "original"
                    } else {
                        "originals"
                    };
                    layout::notice(
                        ui,
                        Glyph::Archive,
                        YELLOW,
                        &format!(
                            "Save and verify {replacing} {noun} in {} before replacing anything. If the rollback backup fails, the restore stops.",
                            snapshot.root().display()
                        ),
                    );
                } else {
                    ui.small("Create missing files only. Existing files will be left alone.");
                }
                ui.small("Files outside this selection stay in place. No automatic reset.");
                if needed && let Some(d) = &dest {
                    let label = match replacing {
                        0 => format!("I confirm {} as the destination.", d.name),
                        1 => format!(
                            "I confirm {} as the destination and approve 1 replacement.",
                            d.name
                        ),
                        _ => format!(
                            "I confirm {} as the destination and approve {replacing} replacements.",
                            d.name
                        ),
                    };
                    layout::option(ui, &mut self.approved, &label);
                }
            }
            if let Some(e) = &self.error {
                ui.colored_label(YELLOW, e);
            }
        });
        let allowed = self.allow(&app.ultimate_sessions, test);
        if let Err(e) = &allowed {
            ui.colored_label(YELLOW, e);
        }
        let enabled = allowed.is_ok()
            && !self.selected.is_empty()
            && (!needed || self.approved)
            && self.error.is_none();
        let mut keep = true;
        layout::footer(ui, "No automatic reset", |ui| {
            let label = if test {
                "Test & verify"
            } else if snapshot.rollback {
                "Restore originals"
            } else {
                "Restore selected"
            };
            if primary(ui, label, enabled) {
                let indices = self.selected.iter().copied().collect();
                if test {
                    app.enqueue_test(
                        (*snapshot).clone(),
                        indices,
                        self.test_folder.clone(),
                        self.target.as_ref().map(|t| t.site.clone()),
                    );
                } else if let Some(device) = dest {
                    app.enqueue_restore(
                        (*snapshot).clone(),
                        device,
                        self.result().unwrap().states.clone(),
                        indices,
                    );
                }
                keep = false;
            }
            if ui.button("Back").clicked() {
                self.page = Page::Files;
                self.approved = false;
                self.error = None;
            }
            if ui.button("Cancel").clicked() {
                keep = false;
            }
        });
        keep
    }

    pub(super) fn show(&mut self, ui: &mut Ui, app: &mut MonkeyCommanderApp) -> bool {
        if self.page != Page::Files {
            return self.confirm(ui, app);
        }
        let previous = self.root.clone();
        let keep = self.preview(ui, &app.ultimate_sessions);
        if std::mem::take(&mut self.go_backup)
            && let Some(t) = &self.target
            && active(t, &app.ultimate_sessions).is_ok()
        {
            app.open_storage_backup(&t.site);
            return false;
        }
        if self.root != previous {
            app.remember_backup_root(&self.root);
        }
        keep
    }

    fn preview(&mut self, ui: &mut Ui, targets: &[UltimateTarget]) -> bool {
        layout::trail(
            ui,
            Glyph::Archive,
            &["C64", "Restore from PC"],
            Some(self.target.as_ref().is_some_and(|t| t.client.protected())),
        );
        let h = (ui.ctx().content_rect().height() - 176.).clamp(190., 620.);
        layout::columns(ui, "recovery-layout", h, |ui, rail| {
            if rail {
                self.sidebar(ui);
            } else {
                self.files(ui, targets);
                if let Some(e) = &self.error {
                    ui.colored_label(YELLOW, e);
                }
            }
        });
        let can_test = !self.selected.is_empty() && self.allow(targets, true).is_ok();
        let can_restore = !self.selected.is_empty() && self.allow(targets, false).is_ok();
        let mut keep = true;
        layout::footer(ui, "No automatic reset", |ui| {
            if self.target.is_some() {
                let label = if self.current.as_ref().is_some_and(|s| s.rollback) {
                    "Review rollback…"
                } else {
                    "Review restore…"
                };
                if primary(ui, label, can_restore) {
                    self.page = Page::Confirm;
                    self.approved = false;
                    self.error = None;
                }
            }
            if ui
                .add_enabled(can_test, egui::Button::new("Test restore to folder…"))
                .clicked()
            {
                self.page = Page::Test;
                self.error = None;
                self.approved = false;
            }
            if ui.button("Cancel").clicked() {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(test)]
#[test]
fn offline_restore_preview_keeps_the_test_action_visible_and_never_offers_device_writes() {
    use egui::{Event, PointerButton, Pos2};
    fn ready<T>(value: T) -> Read<T> {
        Read {
            worker: None,
            cancel: Arc::new(AtomicBool::new(false)),
            result: Some(Ok(value)),
        }
    }
    let root = std::env::temp_dir();
    let snapshot = Arc::new(Snapshot {
        path: root.join("snapshots/offline.json"),
        id: "test".into(),
        device: "C64 Brown Bread Bin with a long display name".into(),
        date: "2026-12-27T17:30:45.000000000Z".into(),
        files: vec![store::Entry {
            path: "/SD/Games/Saves/High Scores.prg".into(),
            size: 8192,
            hash: "A".repeat(64),
            config: false,
            rollback_for: None,
        }],
        rollback: false,
    });
    let mut review = Recovery::new(root.join("mc-missing-test-history"), None, None);
    let mut earlier = (*snapshot).clone();
    earlier.path = root.join("snapshots/earlier.json");
    earlier.date = "2026-12-27T16:15:30.000000000Z".into();
    earlier.rollback = true;
    let dates = [backup_date(&snapshot.date), backup_date(&earlier.date)];
    review.history = ready((vec![snapshot.clone(), Arc::new(earlier)], 0));
    review.change(snapshot);
    review.comparison = Some(ready(Comparison {
        device: None,
        states: vec![],
    }));
    review.selected.insert(0);
    let ctx = egui::Context::default();
    theme::apply(&ctx, &Default::default());
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    let mut frame = |events: Vec<Event>| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |ui| {
                dialog(ui.ctx(), "storage-review", 870., |ui| {
                    ui.set_width(870.);
                    ui.spacing_mut().item_spacing.y = 8.;
                    review.preview(ui, &[])
                });
            },
        );
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else {
                    return None;
                };
                let center = t.pos + t.galley.size() * 0.5;
                (shape.clip_rect.contains(center) && bounds.contains(center))
                    .then_some((t.galley.job.text.clone(), center))
            })
            .collect::<HashMap<_, _>>()
    };
    for _ in 0..3 {
        frame(vec![]);
    }
    let labels = frame(vec![]);
    assert_ne!(labels[&dates[0]].y, labels[&dates[1]].y);
    for label in [
        "High Scores.prg",
        "PC test",
        "Test restore to folder…",
        "Cancel",
        "Dated backups",
    ] {
        assert!(labels.contains_key(label), "Missing {label} in {labels:?}");
    }
    assert!(!labels.contains_key("Review restore…"));
    let pos = labels["Test restore to folder…"];
    let click = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    frame(vec![Event::PointerMoved(pos), click(true)]);
    frame(vec![click(false)]);
    assert!(review.page == Page::Test && !review.approved);
}
