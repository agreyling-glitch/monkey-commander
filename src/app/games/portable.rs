//! Portable library is a PC-only transfer. The receiving catalogue remains
//! active until the user explicitly opens the new, independent copy.
use super::*;
use crate::app::{
    backup::{self, layout},
    ultimate::configuration::nav,
};
use monkey_commander_infra::safety;
use std::path::Component;
mod archive;
mod catalogue;
#[cfg(test)]
pub(in crate::app) mod tests;

fn local_path(path: &Path) -> bool {
    if !path.is_absolute()
        || is_remote(path)
        || path.components().any(|p| matches!(p, Component::ParentDir))
    {
        return false;
    }
    #[cfg(windows)]
    if !matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),std::path::Prefix::Disk(_)))
    {
        return false;
    }
    true
}

pub(in crate::app) fn check_local(path: &Path) -> Result<(), String> {
    if !local_path(path) {
        return Err("Choose a local PC path.".into());
    }
    let mut ancestors = path.ancestors().collect::<Vec<_>>();
    #[cfg(windows)]
    if ancestors.last().is_some_and(|root| {
        use monkey_commander_infra::drives;
        drives::kind(root) == drives::DriveKind::Network
    }) {
        return Err("Mapped network drives cannot be used for an offline transfer.".into());
    }
    while let Some(p) = ancestors.pop() {
        let meta = match fs::symlink_metadata(p) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(format!("Cannot check {} · {e}", p.display())),
        };
        #[cfg(windows)]
        let link = {
            use std::os::windows::fs::MetadataExt;
            meta.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let link = meta.is_symlink();
        if link {
            return Err(format!(
                "Links and junctions are not supported · {}",
                p.display()
            ));
        }
    }
    Ok(())
}

fn check_folder(folder: &Path) -> Result<(), String> {
    check_local(folder)?;
    if !folder.is_dir() {
        return Err("Choose an existing local folder.".into());
    }
    Ok(())
}

impl Library {
    pub(in crate::app) fn open_portable(&mut self) {
        self.init();
        self.visible = true;
        self.focus = true;
        if self.portable.is_none() {
            self.portable = Some(Box::new(Dialog::new(self)));
        }
    }

    fn switch_catalogue(&mut self, imported: Option<(PathBuf, Collection)>) {
        let mut next = Self::default();
        if let Some((root, db)) = imported {
            next.filter = db.category.min(CONTINUE);
            next.path = Some(root.join("game-library.json"));
            next.db = db;
            next.imported = true;
            next.freezer.isolated = true;
            next.rebuild();
            next.detect_copies();
        }
        next.open();
        if !next.error.is_empty() {
            self.status = next.error;
            return;
        }
        if let Some((stop, _)) = &self.hashing {
            stop.store(true, Ordering::Relaxed);
        }
        next.playing = std::mem::take(&mut self.playing);
        next.session_modes = std::mem::take(&mut self.session_modes);
        *self = next;
    }
}

enum Reply {
    Reopened(PathBuf, Collection),
    Created(archive::Review),
    Review(archive::Review),
    Linked(usize, catalogue::Location),
    Imported(PathBuf, Collection),
}

pub(super) struct Dialog {
    pub(super) close: bool,
    main: bool,
    folder: PathBuf,
    artwork: Vec<PathBuf>,
    profiles: Vec<PathBuf>,
    include_art: bool,
    include_profiles: bool,
    include_saves: bool,
    saves: Vec<(bool, freezer::SavedGame)>,
    sizes: Option<backup::Read<archive::Sizes>>,
    review: Option<archive::Review>,
    incoming: bool,
    imported: Option<(PathBuf, Collection)>,
    worker: Option<JoinHandle<Result<Reply, String>>>,
    activity: &'static str,
    error: String,
}

fn folder(ui: &mut Ui, label: &str, path: &mut PathBuf) -> Result<(), String> {
    ui.strong(label);
    ui.horizontal(|ui| {
        let text = path.display().to_string();
        ui.add_sized(
            vec2((ui.available_width() - 108.).max(120.), 28.),
            egui::Label::new(&text).truncate(),
        )
        .on_hover_text(&text);
        if ui.button("Browse…").clicked()
            && let Some(p) = pick::explorer_folder(0, path, label, || true)?
        {
            check_folder(&p)?;
            *path = p;
        }
        Ok(())
    })
    .inner
}

fn row(
    ui: &mut Ui,
    icon: Glyph,
    label: &str,
    detail: String,
    mut choice: Option<&mut bool>,
    verified: bool,
    amount: &str,
) -> bool {
    let mut changed = false;
    let included = choice.as_deref().copied().unwrap_or(true);
    layout::item(ui, false, |ui| {
        if !verified {
            if let Some(v) = choice.as_deref_mut() {
                changed = layout::check(ui, v, false, true)
                    .on_hover_text(label)
                    .changed();
            } else {
                layout::check(ui, &mut true, false, false)
                    .on_hover_text("The catalogue is required.");
            }
        }
        backup::icon(ui, icon, identity::ink(Color32::from_rgb(108, 171, 241)));
        let lines = layout::lines(ui, label, &detail, label, 105.);
        if let Some(v) = choice
            && ui
                .interact(
                    lines.rect,
                    lines.id.with("toggle-inclusion"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            *v = !*v;
            changed = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.small(if included { amount } else { "—" });
            if verified {
                backup::icon(ui, Glyph::Check, TEAL);
            }
        });
    });
    changed
}

fn stamp() -> String {
    chrono::Local::now()
        .format("%Y-%m-%d %H-%M-%S%.3f")
        .to_string()
}

impl Dialog {
    pub(super) fn new(lib: &Library) -> Self {
        let artwork = lib
            .db
            .games
            .iter()
            .filter_map(|g| g.art.clone())
            .filter(|p| local_path(p))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let mut error = String::new();
        let profiles = lib
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(|root| {
                let folder = root.join("Ultimate profiles");
                check_local(&folder)
                    .and_then(|_| ultimate::configuration::read_library(&folder))
                    .map(|items| {
                        items
                            .into_iter()
                            .filter(|(_, s)| !ultimate::configuration::is_recovery(s))
                            .map(|(path, _)| path)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_else(|e| {
                        error = e;
                        vec![]
                    })
            })
            .unwrap_or_default();
        let folder = config::home();
        Self {
            close: false,
            main: false,
            folder,
            include_art: !artwork.is_empty(),
            artwork,
            profiles,
            include_profiles: false,
            include_saves: false,
            saves: vec![],
            sizes: None,
            review: None,
            incoming: false,
            imported: None,
            worker: None,
            activity: "",
            error,
        }
    }

    pub(super) fn return_to_main(lib: &Library) -> Self {
        Self {
            main: true,
            ..Self::new(lib)
        }
    }
    pub(super) fn busy(&self) -> bool {
        self.worker.is_some()
    }

    fn start(
        &mut self,
        activity: &'static str,
        task: impl FnOnce() -> Result<Reply, String> + Send + 'static,
    ) {
        self.error.clear();
        self.activity = activity;
        self.worker = Some(std::thread::spawn(task));
    }

    fn poll(&mut self, lib: &mut Library) {
        if self.worker.as_ref().is_some_and(|j| j.is_finished()) {
            let result = self
                .worker
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Portable library operation stopped.".into()));
            match result {
                Ok(Reply::Reopened(path, db)) => {
                    lib.switch_catalogue(Some((path, db)));
                    self.close = true;
                }
                Ok(Reply::Created(r)) => {
                    self.review = Some(r);
                    self.incoming = false
                }
                Ok(Reply::Review(r)) => {
                    self.review = Some(r);
                    self.incoming = true
                }
                Ok(Reply::Linked(i, loc)) => self.review.as_mut().unwrap().locations[i] = loc,
                Ok(Reply::Imported(path, db)) => self.imported = Some((path, db)),
                Err(e) => self.error = e,
            }
        }
    }

    fn selection(&self, lib: &Library) -> archive::Selection {
        archive::Selection {
            db: lib.db.clone(),
            artwork: if self.include_art {
                self.artwork.clone()
            } else {
                vec![]
            },
            profiles: if self.include_profiles {
                self.profiles.clone()
            } else {
                vec![]
            },
            saves: self
                .saves
                .iter()
                .filter(|(yes, _)| self.include_saves && *yes)
                .map(|(_, s)| s.clone())
                .collect(),
        }
    }
    fn export(&mut self, ui: &mut Ui, lib: &Library, can_write: bool) {
        if let Err(e) = folder(ui, "Save archive to", &mut self.folder) {
            self.error = e
        }
        ui.add_space(6.);
        if self.saves.is_empty() {
            self.saves = lib
                .freezer
                .portable_saves()
                .into_iter()
                .map(|s| (false, s))
                .collect();
        }
        let selected = self.saves.iter().filter(|(yes, _)| *yes).count();
        if self.sizes.is_none() {
            let selection = self.selection(lib);
            self.sizes = Some(backup::Read::start(move |stop| {
                archive::measure(selection, stop)
            }));
        }
        let job = self.sizes.as_mut().unwrap();
        job.poll(ui.ctx());
        let amounts = job.result.as_ref().and_then(|r| r.as_ref().ok()).copied();
        let amount = |i: usize| amounts.map_or_else(|| "…".to_string(), |a| format_size(a.0[i]));
        ui.horizontal(|ui| {
            ui.strong("Include in archive");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                match &job.result {
                    Some(Ok(a)) => {
                        ui.small(format!("{} uncompressed", format_size(a.0.iter().sum())));
                    }
                    Some(Err(e)) => {
                        ui.colored_label(YELLOW, "Size unavailable")
                            .on_hover_text(e);
                    }
                    None => {
                        ui.small("Measuring…");
                    }
                }
            });
        });
        let mut dirty = false;
        layout::list().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            dirty |= row(
                ui,
                Glyph::Document,
                "Catalogue",
                format!(
                    "{} · {} and links",
                    layout::count(lib.index.titles.len(), "title"),
                    layout::count(lib.db.games.len(), "version")
                ),
                None,
                false,
                &amount(0),
            );
            ui.add_enabled_ui(!self.artwork.is_empty(), |ui| {
                dirty |= row(
                    ui,
                    Glyph::Image,
                    "Artwork",
                    layout::count(self.artwork.len(), "local cover"),
                    Some(&mut self.include_art),
                    false,
                    &amount(1),
                );
            });
            ui.add_enabled_ui(!self.profiles.is_empty(), |ui| {
                dirty |= row(
                    ui,
                    Glyph::Gear,
                    "Named profiles",
                    layout::count(self.profiles.len(), "saved configuration"),
                    Some(&mut self.include_profiles),
                    false,
                    &amount(2),
                );
            });
            ui.add_enabled_ui(!self.saves.is_empty(), |ui| {
                let text = if lib.freezer.checking_saves() {
                    "Checking supported saves…".to_string()
                } else if self.saves.is_empty() {
                    "No supported Monkey Freeze saves".into()
                } else {
                    format!(
                        "{selected} of {}",
                        layout::count(self.saves.len(), "Monkey Freeze save")
                    )
                };
                dirty |= row(
                    ui,
                    Glyph::Drive,
                    "Saved games",
                    text,
                    Some(&mut self.include_saves),
                    false,
                    &amount(3),
                );
            });
        });
        if self.include_saves {
            ui.strong("Supported saves");
            ui.small("Only select trusted standalone PRG saves. They contain game memory and may include a screenshot.");
            for (checked, s) in &mut self.saves {
                let name = s.path.file_stem().unwrap_or_default().to_string_lossy();
                ui.push_id(&s.path, |ui| {
                    dirty |= ui
                        .checkbox(
                            checked,
                            format!("{} · Slot {} · {name}", s.game.name, s.slot),
                        )
                        .on_hover_text(s.path.display().to_string())
                        .changed();
                });
            }
        }
        if dirty {
            self.sizes = None;
            ui.ctx().request_repaint();
        }
        ui.collapsing("Excluded items",|ui|{
layout::notice(ui,Glyph::Info,TEXT_SOFT(),"Game media, ROMs, native and Action Replay checkpoints, expansion memory, recovery profiles, connections, credentials, device locks and Safe Mode stay on this PC.");
            ui.small("Remote and Assembly64 entries travel as offline filenames. Custom cover images are saved as PNG.");
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Preview import…").clicked()
                && let Some(path) = pick::portable_library(&self.folder)
            {
                self.start("Checking archive and SHA-256 hashes…", move || {
                    archive::preview(path).map(Reply::Review)
                });
            }
            if ui.add_enabled(can_write,egui::Button::new("Open imported folder…"))
                .on_hover_text("Open a trusted local copy you imported earlier. This switches libraries for this session.")
                .clicked() {
                match pick::explorer_folder(0,&self.folder,"Open trusted imported library folder",||true){
                    Ok(Some(path))=>self.start("Checking local catalogue and media paths…",move||{
                        archive::reopen(&path).map(|db|Reply::Reopened(path,db))
                    }),
                    Ok(None)=>{},
                    Err(e)=>self.error=e,
                }
            }
            let ready =
                can_write && (!self.include_saves || self.saves.iter().any(|(yes, _)| *yes));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled_ui(ready, |ui| panels::primary(ui, "Create & verify"))
                    .inner
                {
let selection = self.selection(lib);self.sizes=None;
                    let path = self.folder.join(format!("Library {}.zip", stamp()));
                    self.start("Creating archive and verifying contents…", move || {
                        archive::create(&path, selection).map(Reply::Created)
                    });
                }
            });
        });
    }

    fn review(&mut self, ui: &mut Ui, lib: &mut Library, can_write: bool) {
        let r = self.review.as_mut().unwrap();
        let linked = r.locations.iter().map(|l| l.found).sum::<usize>();
        let count = r.locations.iter().map(|l| l.links.len()).sum::<usize>();
        if let Some((path, _)) = &self.imported {
            ui.colored_label(
                TEAL,
                "Your active catalogue and protection settings are unchanged.",
            );
            panels::section(ui, Glyph::Folder, "Imported copy", |ui| {
                ui.label(path.display().to_string());
                ui.strong(format!(
                    "{} titles · {} versions · {linked} of {count} media links found",
                    r.titles, r.versions
                ));
                if count > linked {
                    ui.label(
                        "Use Library Sources in the imported copy to reconnect missing files.",
                    );
                }
                ui.small("Opening the copy switches this session only. Use Manage → Return to main library to switch back.");
            });
            ui.horizontal(|ui| {
                if ui.button("Done").clicked() {
                    self.close = true
                }
                if panels::primary(ui, "Open imported copy") {
                    lib.switch_catalogue(self.imported.take());
                    self.close = true;
                }
            });
            return;
        }
        if self.incoming {
            if let Err(e) = folder(
                ui,
                "Create a new Imported library folder in",
                &mut self.folder,
            ) {
                self.error = e
            }
            ui.small("Import makes a separate copy. Only open archives you trust. Hashes check integrity, not authorship.");
        } else {
            ui.colored_label(
                TEAL,
                "SHA-256 verified · The original library is unchanged.",
            );
        }
        panels::section(
            ui,
            Glyph::Archive,
            &format!(
                "Archive contents · {} uncompressed",
                format_size(r.bytes as u64)
            ),
            |ui| {
                row(
                    ui,
                    Glyph::Document,
                    "Catalogue",
                    format!(
                        "{} · {}",
                        layout::count(r.titles, "title"),
                        layout::count(r.versions, "version")
                    ),
                    None,
                    true,
                    &format_size(r.sizes.0[0]),
                );
                for (i, (icon, name, n)) in [
                    (Glyph::Image, "Artwork", r.artwork),
                    (Glyph::Gear, "Named profiles", r.profiles),
                    (Glyph::Drive, "Saved games", r.saves),
                ]
                .into_iter()
                .enumerate()
                {
                    if n > 0 {
                        row(
                            ui,
                            icon,
                            name,
                            layout::count(n, "file"),
                            None,
                            true,
                            &format_size(r.sizes.0[i + 1]),
                        );
                    }
                }
            },
        );
        let mut relink = None;
        if self.incoming && count > 0 {
            panels::section(
                ui,
                Glyph::Folder,
                &format!("Media locations · {linked} of {count} linked"),
                |ui| {
                    ui.small("Choose a folder with matching relative filenames, or leave links offline. Existing files stay in place.");
                    for (i, location) in r.locations.iter_mut().enumerate() {
                        ui.push_id(i, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(format!(
                                    "{} · {}/{}",
                                    location.label,
                                    location.found,
                                    location.links.len()
                                ))
                                .on_hover_text(
                                    location
                                        .links
                                        .iter()
                                        .take(8)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                        .join("\n"),
                                );
                                let selected = location.folder.as_ref().map_or_else(
                                    || "Offline".to_string(),
                                    |f| f.display().to_string(),
                                );
                                ui.add_sized(
                                    vec2((ui.available_width() - 174.).max(65.), 24.),
                                    egui::Label::new(&selected).truncate(),
                                )
                                .on_hover_text(selected);
                                if ui.button("Relink…").clicked() {
                                    match pick::explorer_folder(
                                        0,
                                        &self.folder,
                                        "Choose matching media folder",
                                        || true,
                                    ) {
                                        Ok(Some(path)) => {
                                            relink = Some((i, location.clone(), path))
                                        }
                                        Ok(None) => {}
                                        Err(e) => self.error = e,
                                    }
                                }
                                if location.folder.is_some() && ui.button("Clear").clicked() {
                                    location.folder = None;
                                    location.found = 0;
                                }
                            });
                        });
                    }
                },
            );
        }
        if let Some((i, mut loc, path)) = relink {
            self.start("Checking media links…", move || {
                loc.link(path)?;
                Ok(Reply::Linked(i, loc))
            });
            return;
        }
        ui.separator();
        let incoming = self.incoming;
        let mut back = false;
        let mut forward = false;
        ui.horizontal(|ui| {
            back = ui
                .button(if incoming {
                    "Back to export"
                } else {
                    "Edit selection"
                })
                .clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                forward = ui
                    .add_enabled_ui(!incoming || can_write, |ui| {
                        panels::primary(
                            ui,
                            if incoming {
                                "Import as a copy"
                            } else {
                                "Review import…"
                            },
                        )
                    })
                    .inner;
            });
        });
        if back {
            self.review = None;
            self.error.clear();
            self.incoming = false;
        } else if forward && incoming {
            let path = self.folder.join(format!("Imported library {}", stamp()));
            let review = r.clone();
            self.start("Verifying and importing a separate copy…", move || {
                archive::import(&path, &review).map(|db| Reply::Imported(path, db))
            });
        } else if forward {
            self.incoming = true;
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, lib: &mut Library) -> Option<Command> {
        self.poll(lib);
        if self.close {
            return None;
        }
        if self.main {
            lib.switch_catalogue(None);
            self.close = true;
            return None;
        }
        let mut command = None;
        let busy = self.busy();
        let title = if self.imported.is_some() {
            "Library imported"
        } else if self.incoming {
            "Review library import"
        } else if self.review.is_some() {
            "Archive verified"
        } else {
            "Portable library"
        };
        let subtitle = self.review.as_ref().map_or_else(
            || "Game Library · Move to another PC".to_string(),
            |r| r.path.display().to_string(),
        );
        if ui.available_width() >= 800. {
            layout::trail(
                ui,
                Glyph::Game,
                &["Game Library", "Manage", "Portable library"],
                None,
            );
        }
        if !busy && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close = true;
            return None;
        }
        if busy {
            ui.add_space(40.);
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.strong(self.activity);
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            return None;
        }
        let height = ui
            .available_height()
            .min(ui.ctx().content_rect().height() - 80.)
            .max(90.);
        layout::columns(ui, "portable-library", height, |ui, rail| {
            if rail {
                layout::section(ui, Glyph::Drive, "ON THIS PC");
                if nav(ui, Glyph::Columns, "Compare profiles", "", false).clicked() {
                    self.close = true;
                    command = Some(Command::CompareProfiles);
                }
                nav(ui, Glyph::Archive, "Portable library", "", true);
                ui.add_space(12.);
                ui.separator();
                layout::section(ui, Glyph::Game, "GAME LIBRARY");
                if let Some(p) = &lib.path {
                    ui.add(
                        egui::Label::new(p.file_name().unwrap_or_default().to_string_lossy())
                            .truncate(),
                    )
                    .on_hover_text(p.display().to_string());
                    if let Some(parent) = p.parent() {
                        ui.add(
                            egui::Label::new(RichText::new(parent.display().to_string()).small())
                                .truncate(),
                        )
                        .on_hover_text(parent.display().to_string());
                    }
                }
                ui.label(format!(
                    "{} · {}",
                    layout::count(lib.index.titles.len(), "title"),
                    layout::count(lib.db.games.len(), "version")
                ));
                ui.add_space(8.);
                layout::notice(
                    ui,
                    Glyph::Info,
                    BLUE(),
                    "Game files stay in their original folders. The archive contains links to them.",
                );
                if ui.available_width() < 300. {
                    ui.add_space((ui.available_height() - 74.).clamp(8., 450.));
                }
                ui.small("Connections, credentials, device locks and Safe Mode stay on each PC.");
            } else {
                if panels::header(ui, Glyph::Archive, title, &subtitle) {
                    self.close = true;
                    return;
                }
                let writable = safety::mode() != safety::Mode::ReadOnly;
                if !writable {
                    ui.colored_label(
                YELLOW,
                "Read Only · You can preview an archive. Creating and importing are disabled.",
            );
                }
                if !self.error.is_empty() {
                    ui.colored_label(YELLOW, &self.error);
                }
                ui.spacing_mut().item_spacing.y = 7.;
                if self.review.is_some() {
                    self.review(ui, lib, writable)
                } else {
                    self.export(ui, lib, writable && lib.job.is_none() && !lib.states.busy())
                }
            }
        });
        command
    }
}
