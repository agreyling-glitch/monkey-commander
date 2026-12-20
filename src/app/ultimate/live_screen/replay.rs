use super::*;
use monkey_commander_infra::ultimate::recording::{Replay, ReplayClip, ReplayExport};
mod timeline;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread::JoinHandle;
use timeline::Review;

#[derive(Clone, Copy)]
enum ExportKind {
    Last30,
    Selection,
    Gif,
}

#[derive(Default)]
struct Progress {
    path: PathBuf,
    percent: AtomicU8,
    cancel: AtomicBool,
}

#[derive(Default)]
pub(super) struct ReplayCapture {
    pub(super) buffer: Option<Replay>,
    pub(super) requested: bool,
    pub(super) visible: bool,
    review: Option<Review>,
    minutes: u8,
    progress: Arc<Progress>,
    pub(super) worker: Option<JoinHandle<Result<PathBuf, String>>>,
}

impl ReplayCapture {
    fn start_export(
        &mut self,
        clip: ReplayClip,
        kind: ExportKind,
        prefs: &config::LiveCapture,
        picture: LivePicture,
        playback: config::Playback,
    ) -> Result<(), String> {
        let folder = prefs.folder.as_ref().ok_or("Choose a capture folder")?;
        let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
        let prefix = if matches!(kind, ExportKind::Last30) {
            "C64_Replay"
        } else {
            "C64_Clip"
        };
        let ext = if matches!(kind, ExportKind::Gif) {
            "gif"
        } else if cfg!(windows) {
            "mp4"
        } else {
            "mkv"
        };
        let path = folder.join(format!("{prefix}_{time}.{ext}"));
        // Freeze the controls here. Subsequent playback changes must not affect this file.
        let export = ReplayExport {
            options: prefs.recording,
            picture: capture::movie_picture(picture),
            playback,
            lossless: prefs.lossless_audio,
        };
        self.progress = Arc::new(Progress {
            path: path.clone(),
            ..Default::default()
        });
        let progress = self.progress.clone();
        self.worker = Some(
            std::thread::Builder::new()
                .name("ultimate-export-replay".into())
                .spawn(move || {
                    let update = |value| {
                        progress.percent.store(value, Ordering::Relaxed);
                        !progress.cancel.load(Ordering::Relaxed)
                    };
                    match kind {
                        ExportKind::Gif => clip.save_gif(&path, export, update)?,
                        _ => {
                            clip.save(&path, export, matches!(kind, ExportKind::Last30), update)?
                        }
                    }
                    Ok(path)
                })
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }

    pub(super) fn show_progress(&self, ui: &mut Ui) {
        let cancelling = self.progress.cancel.load(Ordering::Relaxed);
        let title = if cancelling {
            tr!("Отмена сохранения…", "Cancelling replay…")
        } else {
            tr!("Сохранение повтора", "Saving replay")
        };
        if export_progress::row(
            ui,
            title,
            &self.progress.path,
            Some(self.progress.percent.load(Ordering::Relaxed)),
            !cancelling,
        ) {
            self.progress.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn poll(&mut self, message: &mut Option<String>) {
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            let result = self
                .worker
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Replay worker stopped".into()));
            *message = Some(match result {
                Ok(path) if path.extension().is_some_and(|ext| ext == "gif") => {
                    trf!("GIF сохранён: {}", "GIF saved: {}", path.display())
                }
                Ok(path) => trf!(
                    "Повтор и снимок сохранены: {}",
                    "Replay and PNG saved: {}",
                    path.display()
                ),
                Err(err) if err == "Export cancelled" => {
                    tr!("Сохранение отменено", "Replay export cancelled").into()
                }
                Err(err) => trf!("Ошибка повтора: {err}", "Replay failed: {err}"),
            });
        }
    }
}

impl Drop for ReplayCapture {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl LiveScreen {
    pub(super) fn enable_replay(&mut self) {
        if let Ok(session) = &self.session {
            let buffer = Replay::default();
            buffer.set_window(self.replay.seconds());
            self.replay.visible = true;
            session.set_replay(Some(buffer.clone()));
            self.replay.buffer = Some(buffer);
            self.keyboard().replay_enabled = true;
        }
    }

    pub(super) fn disable_replay(&mut self) {
        if let Ok(session) = &self.session {
            session.set_replay(None);
        }
        self.replay.live();
        self.replay.visible = false;
        self.replay.buffer = None;
        self.keyboard().replay_enabled = false;
    }

    pub(super) fn export_playback(&self) -> config::Playback {
        let mut playback = self.playback;
        playback.muted |= self.monitor_off;
        playback
    }

    pub(super) fn save_replay(&mut self, prefs: &config::LiveCapture) -> Result<(), String> {
        let clip = self
            .replay
            .buffer
            .as_ref()
            .ok_or("Replay is off")?
            .snapshot()?;
        self.replay.start_export(
            clip,
            ExportKind::Last30,
            prefs,
            self.picture,
            self.export_playback(),
        )
    }
}
