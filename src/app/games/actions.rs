//! Common commands for cover tiles, inspector rows, the More button and keys.
use super::*;
use navigation::Shortcut;
mod menu;
mod settings;
use menu::{item, submenu};

#[cfg(test)]
mod tests;

pub(super) enum GameDialog {
    Vice(Box<vice::Picker>),
    StartSet,
    StartCopy,
    Disk(Box<disk_launch::Review>),
    CopyPlay(Box<copy_play::Review>),
    Rename { title: String, focus: bool },
    Settings,
    Versions(versions::Manager),
}

pub(super) fn play_label(game: &Game, disk: usize, run: bool) -> (&'static str, bool) {
    let path = &game.files[disk];
    if game.music() {
        ("Play soundtrack", false)
    } else if run && ext(path) == "D64" {
        ("Mount & run", false)
    } else if matches!(MediaAction::for_path(path), Some(MediaAction::Mount { .. })) {
        ("Mount in A", true)
    } else {
        ("Play", false)
    }
}

pub(super) fn blocked(
    game: &Game,
    disk: usize,
    target: Option<&UltimateTarget>,
    freezer: &freezer::Browser,
    media: &badges::Media,
    frozen: bool,
    busy: bool,
) -> Option<&'static str> {
    if frozen {
        return Some("Resume the paused game first.");
    }
    if busy {
        return Some("Wait for the current operation to finish.");
    }
    if media.missing_disk(game, disk) {
        return Some("File missing. Use Locate replacement… to reconnect it.");
    }
    let path = &game.files[disk];
    if game.release.is_none() && freezer.indexing(path) {
        return Some("Checking this PRG version…");
    }
    if let Some((site, _)) = url::split(path) {
        if target.is_none_or(|t| t.site != site) {
            return Some("Choose the Ultimate holding this file.");
        }
    } else if target.is_none() {
        return Some("Connect an Ultimate first.");
    }
    None
}

impl Library {
    pub(super) fn resolve_destination(&mut self, targets: &[UltimateTarget]) {
        // An unavailable selection deliberately points past the list. Enter,
        // saves and storage scans must never fall through to a different machine.
        self.target = self.active_device.as_ref().map_or(0, |id| {
            targets
                .iter()
                .position(|t| states::device(t) == *id)
                .unwrap_or(targets.len())
        });
    }

    fn play_blocker(&self, target: Option<&UltimateTarget>) -> Option<&'static str> {
        let game = &self.db.games[self.selected];
        blocked(
            game,
            self.disk,
            target,
            &self.freezer,
            &self.media,
            self.frozen,
            self.job.is_some() || self.states.busy(),
        )
    }

    // All three entry points honour the same launch rules. A one-off destination
    // never changes the device used for the next launch or another file panel.
    pub(super) fn play_selected(
        &mut self,
        target: Option<&UltimateTarget>,
        run: bool,
        cmd: &mut Option<Command>,
    ) {
        if let Some(reason) = self.play_blocker(target) {
            self.status = reason.into();
            return;
        }
        let Some(t) = target.cloned() else { return };
        let i = self.selected;
        let disk = self.disk;
        let game = &self.db.games[i];
        let path = &game.files[disk];
        if game.release.is_none() && MediaAction::for_path(path)==Some(MediaAction::PlaySid) {
            *cmd=Some(Command::Sid(t,path.clone(),true));
            return;
        }
        if disk_launch::image(path) {
            self.open_disk_review(t, false, run && ext(path) == "D64");
            return;
        }
        let (_, just_mount) = play_label(game, disk, run);
        let with_controls = !just_mount && !game.music();
        if with_controls
            && game.release.is_none()
            && self.freezer.mode(
                path,
                if self.db.freeze_options.remember {
                    &self.db.freeze_overrides
                } else {
                    &self.session_modes
                },
            ) == Some(freezer::Mode::Always)
        {
            *cmd = Some(Command::Tool(t, FreezeTool::Game(Some(path.clone()))));
            return;
        }
        let key = &self.index.title(i).key;
        let lights = if with_controls {
            self.db.lighting.selected(key)
        } else {
            None
        };
        let ports = with_controls.then(|| self.port_preference(i));
        let game = game.clone();
        self.status = format!("Opening {} on {}", game.title, t.name);
        self.job = Some(std::thread::spawn(move || {
            launch(&game, disk, &t, run)?;
            let event = ports.map(|p| p.apply(&t));
            let warning = lighting::apply(&t, lights);
            Ok(Reply::Played(i, just_mount, t, false, event, warning))
        }));
    }

    pub(super) fn game_shortcut(
        &mut self,
        key: Shortcut,
        target: Option<&UltimateTarget>,
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        let t = self.index.title(self.selected);
        match key {
            Shortcut::Play => self.play_selected(target, true, cmd),
            Shortcut::Rename => {
                self.game_dialog = Some(GameDialog::Rename {
                    title: t.name.clone(),
                    focus: true,
                })
            }
            Shortcut::Remove => self.request_remove(self.selected),
            Shortcut::Favourite => {
                for &j in &t.members {
                    self.db.games[j].favourite = !t.fav;
                }
                *dirty = true;
            }
            Shortcut::Menu => {} // Positioned when the selected cell is drawn.
        }
    }

    pub(super) fn game_popup(
        &mut self,
        response: &Response,
        keyboard: bool,
        targets: &[UltimateTarget],
        folder: &Path,
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        let id = egui::Popup::default_response_id(response);
        if keyboard {
            self.menu_position = Some(
                response
                    .rect
                    .intersect(response.ctx.content_rect())
                    .center(),
            );
            egui::Popup::open_id(&response.ctx, id);
        } else if response.secondary_clicked() {
            self.menu_position = response.interact_pointer_pos();
        }
        let popup = egui::Popup::context_menu(response)
            .at_position(self.menu_position.unwrap_or(response.rect.center()));
        popup.show(|ui| self.game_actions(ui, targets, folder, dirty, cmd));
    }

    pub(super) fn game_actions(
        &mut self,
        ui: &mut Ui,
        targets: &[UltimateTarget],
        folder: &Path,
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        menu::style(ui, 316.);
        menu_scroll(ui, |ui| self.action_rows(ui, targets, folder, dirty, cmd));
    }

    fn action_rows(
        &mut self,
        ui: &mut Ui,
        targets: &[UltimateTarget],
        folder: &Path,
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        let i = self.selected;
        let target = targets.get(self.target);
        let g = &self.db.games[i];
        let path = &g.files[self.disk];
        let local = g.release.is_none() && !is_remote(path);
        let assembly = g.release.is_some();
        let audio = g.music();
        let location = if assembly {
            g.location()
        } else {
            path.display().to_string()
        };
        let missing = self.media.is_missing(g);
        let busy = self.job.is_some() || self.states.busy();
        let wait = busy.then_some("Wait for the current operation to finish.");
        let (label, mount) = play_label(g, self.disk, true);
        let d64 = ext(path) == "D64";
        let title = self.index.title(i);
        let fav = title.fav;
        let multiple = title.members.len() > 1;
        let grouped = disk_launch::grouped(g);
        let copy = copy_play::eligible(g);
        menu::header(ui, self, target, &location);
        if missing {
            menu::missing(ui);
        } else {
            let reason = self.play_blocker(target);
            if menu::launch(ui, label, reason) {
                self.play_selected(target, true, cmd);
            }
            if d64 && item(ui, Glyph::Drive, "Mount in A", "", reason) {
                self.play_selected(target, false, cmd);
            }
            let route = if mount { "Mount on…" } else { "Play on…" };
            submenu(ui, Glyph::Microchip, route, 364., |ui| {
                self.destination_menu(ui, targets, dirty, cmd)
            });
        }
        if grouped && item(ui, Glyph::Drive, "Use as disk set", "", wait) {
            self.game_dialog = Some(GameDialog::StartSet);
        }
        if copy && item(ui, Glyph::Copy, "Copy to and play…", "", wait.or(self.frozen.then_some("Resume the paused game first."))) {
            self.open_copy_play(targets, target);
        }
        if !audio {
            if self.freezer.can_resume(i, self.frozen) && !missing {
                self.freezer.continue_button(
                    ui,
                    i,
                    target.filter(|_| self.play_blocker(target).is_none()),
                    &mut self.states,
                    cmd,
                    self.frozen,
                );
            }
            if item(ui, Glyph::Archive, "Saved Games…", "", None) {
                self.freezer.version(i);
            }
        }
        menu::group(ui, "Library");
        if item(
            ui,
            Glyph::Star,
            if fav {
                "Remove from favourites"
            } else {
                "Add to favourites"
            },
            "Ctrl+D",
            None,
        ) {
            self.game_shortcut(Shortcut::Favourite, target, dirty, cmd);
        }
        if multiple || self.db.games[i].files.len() > 1 {
            submenu(ui, Glyph::Columns, "Versions & copies", 338., |ui| {
                self.version_menu(ui, dirty)
            });
        } else if item(ui, Glyph::Columns, "Manage versions…", "", None) {
            self.open_versions();
        }
        if !audio && item(ui, Glyph::Gear, "Game settings…", "", None) {
            self.game_dialog = Some(GameDialog::Settings);
        }
        if item(ui, Glyph::Pencil, "Rename title…", "F2", wait) {
            self.game_shortcut(Shortcut::Rename, target, dirty, cmd);
        }
        if item(ui, Glyph::Book, "Game details…", "", None) {
            self.metadata.start_edit(self.index.title(i), &self.db);
        }
        submenu(ui, Glyph::Image, "Artwork", 272., |ui| {
            if item(ui, Glyph::Fullscreen, "Enlarge artwork", "F3", None) {
                let key = &self.index.title(i).key;
                self.viewer
                    .open(key, self.db.inspector && self.metadata.viewing(key));
            }
            self.cover_button(ui, dirty);
            if self.freezer.has_saves(i)
                && item(ui, Glyph::Camera, "Use saved screenshot…", "", None)
            {
                self.freezer.version(i);
            }
            if !audio && item(ui, Glyph::Search, "Match sources…", "", None) {
                self.match_sources();
            }
        });
        menu::group(ui, if assembly { "Assembly64" } else { "Files" });
        if local {
            if item(ui, Glyph::Folder, "Open containing folder", "", None)
                && let Some(parent) = self.db.games[i].files[self.disk].parent()
                && let Err(e) = fsops::open_external(parent)
            {
                self.status = e.to_string();
            }
            if item(ui, Glyph::Search, "Locate replacement…", "", wait) {
                self.locate_replacement(i);
            }
        } else if assembly && item(ui, Glyph::Download, "Download a local copy…", "", wait) {
            self.download_copy(folder);
        }
        if item(
            ui,
            Glyph::Copy,
            if assembly {
                "Copy release location"
            } else {
                "Copy file path"
            },
            "",
            None,
        ) {
            ui.ctx().copy_text(location);
            self.status = "Location copied".into();
        }
        menu_sep(ui);
        if item(ui, Glyph::Trash, "Remove from library…", "Delete", wait) {
            self.request_remove(i);
        }
    }

    fn destination_menu(
        &mut self,
        ui: &mut Ui,
        targets: &[UltimateTarget],
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        if vice::eligible(&self.db.games[self.selected].files[self.disk]) {
            let why = (self.job.is_some()||self.states.busy()).then_some("Wait for the current operation to finish.");
            if item(ui,Glyph::Desktop,"VICE · This PC…","",why) {
                self.open_vice();
            }
            menu_sep(ui);
        }
        if !targets.is_empty() {
            menu_title(ui, "Use once for this launch");
            for t in targets {
                let reason = self.play_blocker(Some(t));
                let label = ultimate::target_label(t);
                let row = menu::option(ui, Glyph::Microchip, &label, false, reason.is_none());
                if let Some(reason) = reason {
                    row.on_hover_text(format!("{label}\n{reason}"));
                } else if row.on_hover_text(label).clicked() {
                    let path = &self.db.games[self.selected].files[self.disk];
                    if ext(path) == "PRG" || disk_launch::image(path) {
                        self.open_disk_review(t.clone(), false, ext(path) == "D64");
                    } else {
                        self.play_selected(Some(t), true, cmd);
                    }
                    ui.close();
                }
            }
            menu_sep(ui);
            submenu(ui, Glyph::Star, "Set default C64", 364., |ui| {
                for (n, t) in targets.iter().enumerate() {
                    let id = states::device(t);
                    let label = ultimate::target_label(t);
                    if menu::option(
                        ui,
                        Glyph::Microchip,
                        &label,
                        self.db.default_ultimate.as_ref() == Some(&id),
                        true,
                    )
                    .on_hover_text(label)
                    .clicked()
                    {
                        self.db.default_ultimate = Some(id.clone());
                        self.active_device = Some(id);
                        self.target = n;
                        *dirty = true;
                        ui.close();
                    }
                }
                if menu::option(
                    ui,
                    Glyph::Minus,
                    "No default",
                    self.db.default_ultimate.is_none(),
                    true,
                )
                .clicked()
                {
                    self.db.default_ultimate = None;
                    *dirty = true;
                    ui.close();
                }
            });
        }
        if item(ui, Glyph::Plus, "Connect Ultimate…", "", None) {
            *cmd = Some(Command::Connect);
        }
    }

    fn version_menu(&mut self, ui: &mut Ui, dirty: &mut bool) {
        let i = self.selected;
        let t = self.index.title(i);
        let count = t.members.len();
        menu_title(
            ui,
            &format!("{count} location{}", if count == 1 { "" } else { "s" }),
        );
        egui::ScrollArea::vertical()
            .max_height(190.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - 8.);
                for &j in &t.members {
                    let g = &self.db.games[j];
                    let icon = if g.preferred {
                        Glyph::Star
                    } else {
                        match g.source() {
                            3 => Glyph::Drive,
                            5 => Glyph::Cloud,
                            _ => Glyph::Desktop,
                        }
                    };
                    let caption = self.source_names.description(g);
                    if menu::option(ui, icon, &caption, i == j, true)
                        .on_hover_text(format!("{caption}\n{}", g.location()))
                        .clicked()
                    {
                        self.selected = j;
                        self.disk = 0;
                        self.tab = 0;
                        ui.close();
                    }
                }
            });
        let g = &self.db.games[i];
        if g.files.len() > 1 {
            submenu(ui, Glyph::Drive, "Select disk", 320., |ui| {
                for (n, p) in g.files.iter().enumerate() {
                    let label = format!(
                        "Disk {}  ·  {}",
                        n + 1,
                        p.file_name().unwrap_or_default().to_string_lossy()
                    );
                    if menu::option(ui, Glyph::Drive, &label, self.disk == n, true)
                        .on_hover_text(p.display().to_string())
                        .clicked()
                    {
                        self.disk = n;
                        ui.close();
                    }
                }
            });
        }
        if t.members.len() > 1 {
            menu_sep(ui);
            if item(
                ui,
                Glyph::Star,
                if g.preferred {
                    "Clear preferred version"
                } else {
                    "Make preferred version"
                },
                "",
                None,
            ) {
                t.toggle_preferred(&mut self.db, i);
                *dirty = true;
            }
        }
        if item(ui, Glyph::Columns, "Manage versions…", "", None) {
            self.open_versions();
        }
    }

    fn download_copy(&mut self, folder: &Path) {
        let Some((release, file)) = self.db.games[self.selected].release.clone() else {
            return;
        };
        let start = if is_remote(folder) {
            Path::new("")
        } else {
            folder
        };
        match pick::explorer_folder(0, start, "Assembly64 — Download folder", || true) {
            Ok(Some(dir)) => {
                self.status = format!("Downloading {}", file.path);
                self.job = Some(std::thread::spawn(move || {
                    let dest = dir.join(file.basename()?);
                    let data = assembly64::download(&release, &file)?;
                    monkey_commander_infra::write_new_file(&dest, &data)
                        .map_err(|e| format!("Could not save {} · {e}", dest.display()))?;
                    Ok(Reply::Downloaded(dest))
                }));
            }
            Ok(None) => {}
            Err(e) => self.status = e,
        }
    }

    pub(super) fn show_game_dialog(
        &mut self,
        ctx: &egui::Context,
        targets: &[UltimateTarget],
        dirty: &mut bool,
        cmd: &mut Option<Command>,
    ) {
        if matches!(self.game_dialog, Some(GameDialog::StartSet)) {
            self.game_dialog = None;
            self.review_grouped_disks(targets);
        } else if matches!(self.game_dialog, Some(GameDialog::StartCopy)) {
            self.game_dialog = None;
            self.open_copy_play(targets, targets.get(self.target));
        }
        let Some(mut dialog) = self.game_dialog.take() else {
            return;
        };
        if let GameDialog::Vice(picker) = &mut dialog {
            if !picker.show(ctx,self,targets) {
                self.game_dialog=Some(dialog);
            }
            return;
        }
        let i = self.selected;
        if i >= self.db.games.len() {
            return;
        }
        let mut close = false;
        use workspace::{Nav, Page};
        let page = match &dialog {
            GameDialog::Disk(review) => Some(if review.editor { Page::Set } else { Page::Play }),
            GameDialog::CopyPlay(_) => Some(Page::Copy),
            _ => None,
        };
        let mut navigation = Nav::Stay;
        let mut modal = egui::Modal::new(Id::unique("library-title-action"));
        if !matches!(dialog, GameDialog::Rename { .. }) {
            modal = modal.frame(egui::Frame::popup(&ctx.global_style()).inner_margin(18));
        }
        let modal = modal.show(ctx, |ui| {
            if let Some(page) = page.filter(|_| workspace::wide(ctx)) {
                ui.set_width((ctx.content_rect().width() - 56.).min(954.));
                let pinned = matches!(&dialog, GameDialog::Disk(review) if review.edition.is_some());
                let (mut body, nav) = workspace::begin(ui, self, targets, page, pinned);
                navigation = nav;
                close = match &mut dialog {
                    GameDialog::Disk(review) => review.show(&mut body, self, targets, cmd),
                    GameDialog::CopyPlay(review) => review.show(&mut body, self, targets, cmd),
                    _ => unreachable!(),
                };
                workspace::finish(ui, body, targets, page);
                return;
            }
            ui.set_width(if page.is_some() {
                (ui.ctx().content_rect().width() - 64.).clamp(300., 610.)
            } else { 425. });
            let t = self.index.title(i);
            match &mut dialog {
                GameDialog::StartSet | GameDialog::StartCopy | GameDialog::Vice(_) => close = true,
                GameDialog::Disk(review) => close = review.show(ui, self, targets, cmd),
                GameDialog::CopyPlay(review) => close = review.show(ui, self, targets, cmd),
                GameDialog::Versions(manager) => {
                    close = manager.show(self, ui, dirty);
                }
                GameDialog::Rename { title, focus } => {
                    close = panels::header(ui, Glyph::Game, "Rename title", &t.name);
                    ui.label(
                        "Change the library name for all versions. Files keep their original names.",
                    );
                    let edit = ui.add(
                        egui::TextEdit::singleline(title)
                            .char_limit(100)
                            .desired_width(f32::INFINITY),
                    );
                    if std::mem::take(focus) {
                        edit.request_focus();
                        let mut state = egui::TextEdit::load_state(ui.ctx(), edit.id).unwrap_or_default();
                        let range = egui::text::CCursorRange::select_all_str(title);
                        state.cursor.set_char_range(Some(range));
                        state.store(ui.ctx(), edit.id);
                    }
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        let allow = !title.trim().is_empty() && title.trim() != t.name;
                        let rename = ui.add_enabled(allow, egui::Button::new("Rename title"));
                        if rename.clicked() || (allow && enter) {
                            t.rename(&mut self.db, title);
                            self.query.clear();
                            *dirty = true;
                            close = true;
                        }
                        close |= ui.button("Cancel").clicked();
                    });
                }
                GameDialog::Settings => {
                    close = settings::show(ui, self, targets.get(self.target), dirty, cmd);
                }
            }
        });
        if !close && !modal.should_close() {
            match navigation {
                Nav::Stay => {}
                Nav::Queue => *cmd = Some(Command::Queue),
                Nav::Details => return,
                Nav::Page(Page::Finder) => {
                    *cmd = Some(Command::Finder);
                    return;
                }
                Nav::Page(Page::Copy) => {
                    self.open_copy_play(targets, targets.get(self.target));
                    return;
                }
                Nav::Page(next) => {
                    if let GameDialog::Disk(review) = &mut dialog {
                        review.switch_page(next == Page::Set, &self.db.games[i]);
                    }
                }
                Nav::Version(index) => {
                    self.select_version(index);
                    // Never carry a checked drive, destination or approved names to another version.
                    if page == Some(Page::Copy) {
                        self.open_copy_play(targets, targets.get(self.target));
                    } else if page == Some(Page::Set) && disk_launch::grouped(&self.db.games[index]) {
                        self.review_grouped_disks(targets);
                    } else if let Some(selection) = finder::Selection::capture(self, targets) {
                        let action = finder::LibraryAction::Play;
                        if let Some(dest) = targets.get(self.target).into_iter().chain(targets)
                            .find(|t| selection.offers(action,t))
                            && let Err(problem) = selection.open(self,targets,action,dest) {
                            self.status = problem;
                        }
                    }
                    return;
                }
            }
            self.game_dialog = Some(dialog);
        }
    }
}
