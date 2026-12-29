use super::*;
use create::Selection;
use monkey_commander_core::job::Reporter;

/// Only keep navigation data in history. The worker drops the reviewed
/// manifest, comparison hashes and pinned login as soon as the task finishes.
#[derive(Clone)]
enum ReturnTo {
    Source {
        site: Site,
        id: String,
        selection: Selection,
        monitor: store::Monitor,
    },
    Snapshot {
        path: PathBuf,
        site: Option<Site>,
    },
}
enum Outcome {
    Backup(PathBuf),
    Rehearsal(PathBuf),
    Restore(Option<PathBuf>),
}

pub(in crate::app) struct Receipt {
    root: PathBuf,
    back: ReturnTo,
    result: Arc<OnceLock<Outcome>>,
}

impl Receipt {
    pub(in crate::app) fn progress(&self, ui: &mut Ui) -> bool {
        if let ReturnTo::Source { monitor, .. } = &self.back {
            progress(ui, &monitor.current());
            return true;
        }
        false
    }

    pub(in crate::app) fn row(&self, ui: &mut Ui, task: &Task, ops: &mut Vec<QueueOp>) {
        if !task.is_finished() {
            ui.small("SHA-256 verification required");
            return;
        }
        let done = matches!(task.state, State::Done(_));
        let result = self.result.get().filter(|_| done);
        let (action, folder) = match result {
            Some(Outcome::Backup(_)) => ("Preview restore", Some(&self.root)),
            Some(Outcome::Rehearsal(path)) => ("Review restore…", Some(path)),
            Some(Outcome::Restore(Some(_))) => ("Review rollback…", Some(&self.root)),
            Some(Outcome::Restore(None)) => ("Compare again", None),
            None => match &self.back {
                ReturnTo::Source { .. } => ("Review backup", None),
                ReturnTo::Snapshot { .. } => ("Review restore…", None),
            },
        };
        if let Some(Outcome::Rehearsal(path)) = result {
            ui.add(
                egui::Label::new(format!("Test verified · {}", path.display()))
                    .wrap()
                    .selectable(true),
            );
        } else if let Some(Outcome::Restore(Some(_))) = result {
            ui.small("Previous files saved and verified on this PC.");
        } else if let State::Failed(reason) = &task.state
            && task.results().is_empty()
        {
            // During the initial scan there are no file rows to expand. Make
            // the offending folder and file details visible without hovering.
            ui.add(
                egui::Label::new(RichText::new(reason).color(YELLOW))
                    .wrap()
                    .selectable(true),
            );
        } else if !done {
            ui.small("Check the current files before retrying. Earlier backups are kept.");
        }
        ui.horizontal_wrapped(|ui| {
            if matches!(task.state, State::Failed(_))
                && let ReturnTo::Source { monitor, .. } = &self.back
                && monitor.current().location.is_some()
                && small_btn(ui, "Show in folder", TEXT_SOFT()).clicked()
            {
                ops.push(QueueOp::StorageLocation(task.id));
            }
            if let Some(path) = folder
                && small_btn(ui, "Open folder", TEXT_SOFT())
                    .on_hover_text(path.display().to_string())
                    .clicked()
            {
                ops.push(QueueOp::Destination(path.clone()));
            }
            if small_btn(ui, action, BLUE()).clicked() {
                ops.push(QueueOp::Storage(task.id));
            }
        });
    }
}

impl MonkeyCommanderApp {
    fn storage_job(
        &mut self,
        root: PathBuf,
        back: ReturnTo,
        title: String,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        work: impl Fn(&mut Reporter) -> Result<(Outcome, String), String> + Send + Sync + 'static,
    ) {
        let spec = OpSpec::Copy {
            sources,
            dest,
            overwrite: false,
        };
        let result = Arc::new(OnceLock::new());
        let output = result.clone();
        let id = self.queue.push_reviewed_copy(spec, title, move |rep| {
            let (result, message) = work(rep)?;
            let _ = output.set(result);
            Ok(message)
        });
        self.backups.insert(id, Receipt { root, back, result });
        self.transfer_review = None;
        self.queue_open = true;
        self.ctx.request_repaint();
    }

    pub(super) fn enqueue_backup(
        &mut self,
        root: PathBuf,
        device: Device,
        selection: Selection,
        plan: Option<Plan>,
    ) {
        let title = format!("Back up to PC · {}", device.name);
        let mut sources: Vec<_> = selection
            .folders
            .iter()
            .map(|p| device.site.path(p))
            .collect();
        if sources.is_empty() {
            sources.push(device.site.path("/"));
        }
        let back = ReturnTo::Source {
            monitor: plan
                .as_ref()
                .map(Plan::monitor)
                .unwrap_or_else(|| device.monitor.clone()),
            site: device.site.clone(),
            id: device.id.clone(),
            selection: selection.clone(),
        };
        self.storage_job(
            root.clone(),
            back,
            title,
            sources,
            root.clone(),
            move |rep| {
                let saved = if let Some(preview) = &plan {
                    preview.run(rep)?
                } else {
                    store::automatic(
                        device.clone(),
                        root.clone(),
                        selection.folders.iter().cloned().collect(),
                        selection.config,
                        selection.skip_logs,
                        rep,
                    )?
                };
                Ok((
                    Outcome::Backup(saved.path),
                    format!(
                        "Backup verified · {} files · {}",
                        saved.files.len(),
                        backup_date(&saved.date)
                    ),
                ))
            },
        );
    }

    pub(super) fn enqueue_test(
        &mut self,
        archive: Snapshot,
        selected: Vec<usize>,
        parent: PathBuf,
        site: Option<Site>,
    ) {
        let back = ReturnTo::Snapshot {
            path: archive.path.clone(),
            site,
        };
        self.storage_job(
            archive.root().to_owned(),
            back,
            format!("Test restore · {}", archive.device),
            vec![archive.path.clone()],
            parent.clone(),
            move |rep| {
                let path = restore::test_restore(&archive, &selected, &parent, rep)?;
                Ok((
                    Outcome::Rehearsal(path),
                    format!("Test restore verified · {} files", selected.len()),
                ))
            },
        );
    }

    pub(super) fn enqueue_restore(
        &mut self,
        archive: Snapshot,
        device: Device,
        statuses: Vec<Status>,
        selected: Vec<usize>,
    ) {
        let back = ReturnTo::Snapshot {
            path: archive.path.clone(),
            site: Some(device.site.clone()),
        };
        let verb = if archive.rollback {
            "Restore originals"
        } else {
            "Restore selected"
        };
        let title = format!("{verb} · {} → {}", archive.device, device.name);
        let dest = device.site.path("/");
        self.storage_job(
            archive.root().to_owned(),
            back,
            title,
            vec![archive.path.clone()],
            dest,
            move |rep| {
                let rollback = restore::restore(&archive, &device, &statuses, &selected, rep)?;
                Ok((
                    Outcome::Restore(rollback.map(|s| s.path)),
                    format!("Restored and verified · {} files", selected.len()),
                ))
            },
        );
    }

    pub(in crate::app) fn show_backup_location(&mut self, id: u64) {
        let Some(Receipt {
            back: ReturnTo::Source {
                site, id, monitor, ..
            },
            ..
        }) = self.backups.get(&id)
        else {
            return;
        };
        let Some((folder, name)) = monitor.current().location else {
            return;
        };
        if monkey_commander_domain::remote::is_remote(&folder)
            && !self
                .storage_target(site)
                .is_some_and(|t| pin(&t).is_ok_and(|d| d.id == *id))
        {
            self.toast("Reconnect the original Ultimate to show this folder.", true);
            return;
        }
        self.show_in_folder(folder, name);
    }
    pub(in crate::app) fn review_storage(&mut self, id: u64) {
        if !self.idle()
            || !self
                .queue
                .tasks
                .iter()
                .any(|t| t.id == id && t.is_finished())
        {
            return;
        }
        let Some(receipt) = self.backups.get(&id) else {
            return;
        };
        let root = receipt.root.clone();
        let dialog = match &receipt.back {
            ReturnTo::Source {
                site,
                id,
                selection,
                ..
            } => {
                let target = self
                    .storage_target(site)
                    .filter(|t| pin(t).is_ok_and(|d| d.id == *id));
                if let Some(Outcome::Backup(path)) = receipt.result.get() {
                    Dialog::Restore(Recovery::new(root, target, Some(path.clone())))
                } else if let Some(t) = target {
                    Dialog::Create(Create::new(root, t, selection.clone()))
                } else {
                    self.toast(
                        "Reconnect the original Ultimate to review this backup.",
                        true,
                    );
                    return;
                }
            }
            ReturnTo::Snapshot { path, site } => {
                let target = site.as_ref().and_then(|s| self.storage_target(s));
                let path = match receipt.result.get() {
                    Some(Outcome::Restore(Some(rollback))) => rollback,
                    _ => path,
                };
                Dialog::Restore(Recovery::new(root, target, Some(path.clone())))
            }
        };
        self.modal = Modal::Storage(Box::new(dialog));
    }
}
