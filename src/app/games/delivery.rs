//! A queued copy owns its destination, file order and verification receipts.
//! Completion has no machine action. Only a separate review can start one.
use super::*;
use monkey_commander_core::{job::FileStatus, queue::Task as QueueTask};
use xfer::edition::{Edition, Source};

#[cfg(test)]
mod hardware;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(in crate::app) use hardware::exercise_copies;

pub(in crate::app) fn playable(path: &Path) -> bool {
    disk_launch::image(path) || ext(path) == "PRG"
}

#[derive(Clone)]
pub(in crate::app) struct Delivery {
    pub(in crate::app) edition: Edition,
    target: UltimateTarget,
    title: String,
    paths: Vec<PathBuf>,
    original: Vec<PathBuf>,
    release: Option<Release>,
    online_ids: Vec<u64>,
    count: usize,
    check_error: Option<String>,
}

impl Delivery {
    fn matches_source(&self, game: &Game) -> bool {
        match (&game.release, &self.release) {
            (Some((r, f)), Some(release)) => release.same(r) && self.online_ids.contains(&f.id),
            (None, None) => self.original == game.files,
            _ => false,
        }
    }

    fn new(plan: copy_play::Plan) -> Result<Self, String> {
        let items = plan
            .files
            .iter()
            .map(|item| {
                let source = match (&plan.release, &item.online) {
                    (Some(release), Some(file)) => Source::Online(release.clone(), file.clone()),
                    (None, None) => Source::File(item.path.clone()),
                    _ => return Err("Review the release file list again.".to_owned()),
                };
                Ok((source, item.name.clone()))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let edition = Edition::new(
            plan.target.site.path(&plan.folder),
            plan.target.client.clone(),
            plan.source.as_ref().map(|t| t.client.clone()),
            items,
        )?
        .with_sizes(plan.files.iter().map(|f| f.size))?;
        let paths: Vec<_> = edition
            .targets()
            .into_iter()
            .zip(&plan.files)
            .filter_map(|(path, item)| item.playable.then_some(path))
            .collect();
        match paths.as_slice() {
            [] => return Err("Select at least one disk or program.".into()),
            [path] if playable(path) => (),
            disks if disks.iter().all(|p| disk_launch::image(p)) => (),
            _ => return Err("Select one program or a single disk edition.".into()),
        }
        Ok(Self {
            edition,
            target: plan.target,
            title: plan.title,
            paths,
            release: plan.release,
            original: plan
                .files
                .iter()
                .filter(|i| i.playable)
                .map(|i| i.path.clone())
                .collect(),
            online_ids: plan
                .files
                .iter()
                .filter(|i| i.playable)
                .filter_map(|i| i.online.as_ref().map(|f| f.id))
                .collect(),
            count: plan.files.len(),
            check_error: None,
        })
    }

    fn enqueue(&self, q: &mut Queue) -> u64 {
        let edition = self.edition.clone();
        let title = format!("Copy to and play · {} → {}", self.title, self.target.name);
        q.push_verified_copy(edition.spec(), title, move |retry, rep| {
            edition.copy(retry, rep)
        })
    }

    fn complete(task: &QueueTask, count: usize) -> bool {
        task.verify
            && matches!(task.state, State::Done(_))
            && count != 0
            && task.results().len() == count
            && task
                .results()
                .iter()
                .all(|f| f.status == FileStatus::Verified)
    }

    fn ready(&self, task: &QueueTask, sessions: &[UltimateTarget]) -> bool {
        self.check_error.is_none()
            && Self::complete(task, self.count)
            && sessions
                .iter()
                .any(|t| copy_play::same_session(t, &self.target))
            && self.edition.verified(task.results())
    }

    pub(in crate::app) fn row(
        &self,
        ui: &mut Ui,
        task: &QueueTask,
        sessions: &[UltimateTarget],
        ops: &mut Vec<QueueOp>,
    ) {
        let verified = task
            .results()
            .iter()
            .filter(|f| f.status == FileStatus::Verified)
            .count();
        let ready = self.ready(task, sessions);
        let reconnect = Self::complete(task, self.count) && !ready;
        // Finished tasks already have a results bar. Show verification progress while copying.
        if self.count > 0 && !task.is_finished() {
            ui.add(egui::ProgressBar::new(verified as f32 / self.count as f32)
                .fill(BLUE()).desired_height(7.));
        }
        ui.small(format!("{verified} of {} verified · SHA-256 required", self.count));
        if reconnect {
            if let Some(error) = &self.check_error {
                ui.colored_label(YELLOW, format!("Launch on hold · {error}"));
            } else {
                ui.colored_label(
                    YELLOW,
                    format!(
                        "Reconnect the original {} at the same address to check its ID and files.",
                        self.target.name
                    ),
                );
            }
            if ui.button("Recheck original device").clicked() {
                ops.push(QueueOp::ReviewLaunch(task.id));
            }
        } else if ready {
            workspace::notice(ui,Glyph::Check,TEAL,&format!(
                "All files verified. The copy is ready on {}. Nothing started. Review now or return to this queue entry later.",self.target.name
            ));
        } else if task.is_finished() {
            ui.colored_label(
                YELLOW,
                "Launch on hold · Retry incomplete files or copy to a fresh folder.",
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add_enabled(ready, egui::Button::new(RichText::new("Review launch").strong()
                .color(if ready {on_accent(BLUE())} else {TEXT_SOFT()})).fill(if ready {BLUE()} else {INPUT_BG()}).min_size(vec2(126.,34.)))
                .on_hover_text("Recheck the destination before choosing how to play. Nothing starts automatically.")
                .on_disabled_hover_text("Every selected file and the original device must be verified.")
                .clicked() { ops.push(QueueOp::ReviewLaunch(task.id)); }
            if ready && ui.button("Done").clicked() { ops.push(QueueOp::Close); }
        });
    }
}

impl MonkeyCommanderApp {
    pub(in crate::app) fn has_edition(&self) -> bool {
        let Some(game) = self.games.db.games.get(self.games.selected) else {
            return false;
        };
        self.editions.values().any(|d| d.matches_source(game))
    }

    pub(in crate::app) fn enqueue_edition(&mut self, plan: copy_play::Plan) {
        match Delivery::new(plan) {
            Ok(delivery) => {
                let id = delivery.enqueue(&mut self.queue);
                self.editions.insert(id, delivery);
                self.transfer_review = None;
                self.queue_open = true;
            }
            Err(error) => {
                self.games.status = error.clone();
                self.toast(error, true);
            }
        }
        self.ctx
            .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    pub(in crate::app) fn review_edition(&mut self, id: u64) {
        if !matches!(self.modal, Modal::None) {
            return;
        }
        let Some(task) = self.queue.tasks.iter().find(|t| t.id == id) else {
            return;
        };
        let Some(delivery) = self
            .editions
            .get(&id)
            .filter(|d| Delivery::complete(task, d.count))
        else {
            return;
        };
        let Some(target) = self
            .ultimate_sessions
            .iter()
            .find(|t| t.site == delivery.target.site && t.http_port == delivery.target.http_port)
            .cloned()
        else {
            self.toast(
                format!(
                    "Reconnect {} at the original address first.",
                    delivery.target.name
                ),
                true,
            );
            return;
        };
        let reconnect = !delivery.ready(task, &self.ultimate_sessions);
        let mut delivery = delivery.clone();
        let check = std::thread::spawn(move || {
            if reconnect {
                delivery.edition = delivery.edition.reconnect(target.client.clone())?;
                delivery.target = target;
            }
            delivery.edition.check_launch()?;
            delivery.check_error = None;
            Ok(delivery)
        });
        self.modal = Modal::Edition(Box::new(Panel {
            lib: Library::default(),
            checking: Some((id, reconnect, check)),
        }));
    }
}

// Reuse the library reviews with a transient entry. It has no catalogue path,
// preferences or sources of its own, and never changes the user's selection.
pub(in crate::app) struct Panel {
    lib: Library,
    checking: Option<(u64, bool, JoinHandle<Result<Delivery, String>>)>,
}

impl Panel {
    pub(super) fn from_selection(mut lib: Library, targets: &[UltimateTarget]) -> Result<Self, String> {
        lib.open_copy_play(targets, None);
        if lib.game_dialog.is_none() {
            return Err(lib.status);
        }
        Ok(Self { lib, checking: None })
    }

    pub(in crate::app) fn from_release(
        targets: &[UltimateTarget],
        preferred: Option<&UltimateTarget>,
        release: Release,
        file: File,
    ) -> Result<Self, String> {
        let path = PathBuf::from(file.basename()?);
        let mut lib = Library::default();
        lib.db.games.push(Game {
            title: release.name.clone(),
            files: vec![path],
            release: Some((release, file)),
            ..Default::default()
        });
        lib.rebuild();
        lib.open_copy_play(targets, preferred);
        if lib.game_dialog.is_none() {
            return Err(lib.status);
        }
        Ok(Self {
            lib,
            checking: None,
        })
    }

    fn prepare(&mut self, delivery: &Delivery) {
        self.lib.db.games.push(Game {
            title: delivery.title.clone(),
            files: delivery.paths.clone(),
            ..Default::default()
        });
        self.lib.rebuild();
        self.lib
            .open_disk_review(delivery.target.clone(), delivery.paths.len() > 1, false);
        if let Some(actions::GameDialog::Disk(review)) = &mut self.lib.game_dialog {
            review.edition = Some(delivery.edition.clone());
        }
    }

    pub(in crate::app) fn show(
        &mut self,
        app: &mut MonkeyCommanderApp,
        ctx: &egui::Context,
        esc: bool,
    ) -> bool {
        let lib = &mut self.lib;
        if let Some(job) = lib.job.as_ref() {
            if !job.is_finished() {
                ctx.request_repaint_after(std::time::Duration::from_millis(70));
                dialog(ctx, "copy-play-submit", 410., |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Rechecking files and applying your selection…");
                    });
                });
                return true;
            }
            let result = lib
                .job
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Launch worker stopped.".into()))
                .and_then(|reply| match reply {
                    Reply::Disk(outcome) => outcome.accept_copy(app),
                    Reply::Played(_, _, target, ..) => {
                        Ok(format!("Program started · {}", target.name))
                    }
                    _ => Err("Unexpected launch result.".into()),
                });
            match result {
                Ok(message) => app.toast(message, false),
                Err(error) => app.toast(error, true),
            }
            return false;
        }
        if esc {
            return false;
        }
        if let Some((_, _, worker)) = &self.checking {
            if !worker.is_finished() {
                ctx.request_repaint_after(std::time::Duration::from_millis(70));
                return dialog(ctx, "copy-play-check", 410., |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Rechecking device ID and every copied file…");
                    });
                    !ui.button("Cancel").clicked()
                });
            }
            let (id, reconnect, worker) = self.checking.take().unwrap();
            let delivery = match worker
                .join()
                .unwrap_or_else(|_| Err("File check stopped.".into()))
            {
                Ok(delivery) => delivery,
                Err(error) => {
                    if let Some(delivery) = app.editions.get_mut(&id) {
                        delivery.check_error = Some(error.clone());
                    }
                    app.toast(error, true);
                    return false;
                }
            };
            if !app
                .queue
                .tasks
                .iter()
                .any(|t| t.id == id && delivery.ready(t, &app.ultimate_sessions))
            {
                app.toast(
                    "Device or verification changed. Review the queue again.",
                    true,
                );
                return false;
            }
            if reconnect {
                app.editions.insert(id, delivery);
                app.toast(
                    "Original Ultimate and copied files verified. Review launch when ready.",
                    false,
                );
                return false;
            }
            self.prepare(&delivery);
            // Only borrow artwork from the exact original. The transient launch
            // entry must keep the verified destination paths and device login.
            self.lib.source_names = versions::SourceNames::new(&app.settings.connections, &app.ultimate_sessions);
            if let Some(index) = app.games.db.games.iter().position(|g| delivery.matches_source(g))
                && let Some(path) = app.games.index.title(index).art.clone() {
                if let Some(texture) = app.games.covers.get(&path) {
                    self.lib.covers.insert(path.clone(), texture.clone());
                }
                self.lib.index.titles[0].art = Some(path);
            }
        }
        if app.games.job.is_some() || app.games.states.busy() {
            app.toast("Wait for the current library operation to finish.", true);
            return false;
        }
        self.lib.frozen = app.has_frozen_game();
        if self.lib.loading.is_some() {
            self.lib.poll(ctx);
        }
        let mut cmd = None;
        self.lib
            .show_game_dialog(ctx, &app.ultimate_sessions, &mut false, &mut cmd);
        match cmd {
            Some(Command::CopyPlay(plan)) => app.enqueue_edition(*plan),
            Some(Command::Queue) => {
                app.queue_open = true;
                return false;
            }
            Some(Command::Finder) => app.actions.push(Action::CommandFinder),
            Some(Command::Connect) => app.open_ultimate_connect(None),
            Some(Command::DeviceLocks(target)) => {
                menubar::protection::request_device_details(ctx, &target)
            }
            _ => {}
        }
        self.lib.game_dialog.is_some() || self.lib.job.is_some()
    }
}
