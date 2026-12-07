use super::*;
use monkey_commander_infra::ultimate::recording::Replay;
use std::sync::mpsc;
use std::thread::JoinHandle;

#[derive(Default)]
pub(super) struct ReplayCapture {
    pub(super) buffer: Option<Replay>,
    pub(super) requested: bool,
    pub(super) worker: Option<JoinHandle<Result<PathBuf, String>>>,
}

impl ReplayCapture {
    pub(super) fn poll(&mut self, message: &mut Option<String>) {
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            let result = self
                .worker
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Replay worker stopped".into()));
            *message = Some(match result {
                Ok(path) => trf!(
                    "Повтор и снимок сохранены: {}",
                    "Replay and PNG saved: {}",
                    path.display()
                ),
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
    pub(super) fn enable_replay(&mut self, prefs: &mut config::LiveCapture) {
        if prefs.folder.is_none() {
            self.release_keyboard();
            Self::toggle_capture_folder(prefs);
        }
        if prefs.folder.is_some()
            && let Ok(session) = &self.session
        {
            let buffer = Replay::default();
            session.set_replay(Some(buffer.clone()));
            self.replay.buffer = Some(buffer);
            self.keyboard().replay_enabled = true;
        }
    }

    pub(super) fn disable_replay(&mut self) {
        if let Ok(session) = &self.session {
            session.set_replay(None);
        }
        self.replay.buffer = None;
        self.keyboard().replay_enabled = false;
    }

    pub(super) fn save_replay(
        &mut self,
        ui: &Ui,
        rect: Option<egui::Rect>,
        folder: Option<&Path>,
        lossless: bool,
    ) -> Result<(), String> {
        let rect = rect.ok_or("Picture unavailable")?;
        let texture = self.texture.as_ref().ok_or("Missing video texture")?;
        let monitor = ui
            .input(|i| i.viewport().monitor_size.map(|s| s * i.pixels_per_point()))
            .ok_or("Monitor resolution unavailable")?;
        let clip = self
            .replay
            .buffer
            .as_ref()
            .ok_or("Replay is off")?
            .snapshot()?;
        let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
        let extension = if cfg!(windows) { "mp4" } else { "mkv" };
        let path = folder
            .ok_or("Choose a capture folder")?
            .join(format!("C64_Replay_{time}.{extension}"));
        let (send, receive) = mpsc::sync_channel::<Result<egui::ColorImage, String>>(1);
        let ctx = ui.ctx().clone();
        let viewport = ctx.viewport_id();
        self.replay.worker = Some(
            std::thread::Builder::new()
                .name("ultimate-save-replay".into())
                .spawn(move || {
                    let result = (|| {
                        let image = receive
                            .recv_timeout(Duration::from_secs(5))
                            .map_err(|_| "Could not capture the replay screenshot")??;
                        let png = super::capture::encode_png(&image).map_err(|e| e.to_string())?;
                        clip.save(&path, &png, lossless)?;
                        Ok(path)
                    })();
                    ctx.request_repaint_of(viewport);
                    result
                })
                .map_err(|e| e.to_string())?,
        );
        picture::capture(
            ui,
            rect,
            texture,
            monitor,
            self.picture,
            self.fullscreen,
            move |image| {
                let _ = send.try_send(image);
            },
        );
        Ok(())
    }
}
