//! Run the folder picker on a worker thread (a separate COM apartment on Windows).
//! Dropping the request during initialization prevents a late dialog from appearing.
use super::*;
use std::sync::mpsc;

type Selection = Result<Option<PathBuf>, String>;

pub(super) struct FolderPicker {
    _active: Arc<()>,
    result: mpsc::Receiver<Selection>,
}

impl FolderPicker {
    pub(super) fn open(ctx: &egui::Context, owner: isize, start: &Path, title: &'static str) -> Self {
        let active = Arc::new(());
        let token = Arc::downgrade(&active);
        let start = start.to_owned();
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        let (tx, result) = mpsc::channel();
        std::thread::spawn(move || {
            let selection = monkey_commander_infra::pick::explorer_folder(
                owner, &start, title, || token.upgrade().is_some(),
            );
            if tx.send(selection).is_ok() {
                ctx.request_repaint_of(viewport);
            }
        });
        Self { _active: active, result }
    }

    pub(super) fn poll(&self) -> Option<Selection> {
        match self.result.try_recv() {
            Ok(value) => Some(value),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                tr!("Диалог выбора папки недоступен", "Folder picker unavailable").into(),
            )),
        }
    }

    #[cfg(test)]
    pub(super) fn completed(value: Selection) -> Self {
        let (tx, result) = mpsc::channel();
        tx.send(value).unwrap();
        Self { _active: Arc::new(()), result }
    }
}
