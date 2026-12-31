//! Decode just the current keeper, independently from scanning and file operations.
use super::*;
use std::time::SystemTime;

#[derive(Default)]
struct Details {
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
    dimensions: Option<(u32, u32)>,
    capture: preview::CaptureInfo,
    error: Option<String>,
}

struct Load {
    cancel: Arc<AtomicBool>,
    rx: Receiver<(Details, Option<egui::ColorImage>)>,
}

impl Drop for Load {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Thumbnail {
    path: Option<PathBuf>,
    load: Option<Load>,
    details: Option<Details>,
    texture: Option<egui::TextureHandle>,
}

impl Thumbnail {
    pub(super) fn clear(&mut self) {
        self.path = None;
        self.details = None;
        self.texture = None;
        if let Some(load) = &self.load {
            load.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn sync(&mut self, ctx: &egui::Context, path: &Path) {
        if self.path.as_deref() != Some(path) {
            self.clear();
            self.path = Some(path.to_path_buf());
        }
        if let Some(load) = &self.load {
            match load.rx.try_recv() {
                Ok((details, pixels)) => {
                    if !load.cancel.load(Ordering::Relaxed) {
                        self.texture = pixels
                            .map(|image| ctx.load_texture("duplicate-preview", image, egui::TextureOptions::LINEAR));
                        self.details = Some(details);
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    if !load.cancel.load(Ordering::Relaxed) {
                        self.details = Some(Details {
                            error: Some(tr!("Предпросмотр прерван", "Preview interrupted").into()),
                            ..Default::default()
                        });
                    }
                }
                Err(TryRecvError::Empty) => return,
            }
            self.load = None;
        }
        if self.details.is_some() {
            return;
        }
        let path = path.to_path_buf();
        let ctx = ctx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, rx) = mpsc::channel();
        // Wait for the previous decode to exit before starting another. Moving through
        // a large group on a NAS must not create a backlog of full-resolution decodes.
        match std::thread::Builder::new().name("duplicate-preview".into()).spawn(move || {
            let mut details = Details::default();
            if let Ok(meta) = std::fs::metadata(&path) {
                details.created = meta.created().ok();
                details.modified = meta.modified().ok();
            }
            let mut pixels = None;
            if media::is_photo(&path) && !flag.load(Ordering::Relaxed) {
                match preview::load_with_capture(&path, &flag, 360) {
                    Ok((preview::Content::Photo { pixels: image, dimensions }, _, capture)) => {
                        pixels = Some(image);
                        details.dimensions = Some(dimensions);
                        details.capture = capture;
                    }
                    Ok(_) => {}
                    Err(error) => details.error = Some(error.to_string()),
                }
            }
            let _ = tx.send((details, pixels));
            ctx.request_repaint();
        }) {
            Ok(_) => self.load = Some(Load { rx, cancel }),
            Err(error) => self.details = Some(Details { error: Some(error.to_string()), ..Default::default() }),
        }
    }

    pub(super) fn show(&self, ui: &mut Ui, path: &Path, size: u64) -> bool {
        let mut enlarge = false;
        ui.horizontal_top(|ui| {
            if let Some(texture) = &self.texture {
                let scale = (120.0 / texture.size_vec2().x).min(86.0 / texture.size_vec2().y);
                let image = egui::Image::new((texture.id(), texture.size_vec2() * scale)).sense(Sense::click());
                enlarge = ui.add(image).on_hover_text(tr!("Увеличить фото", "Enlarge photo")).clicked();
            }
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(path.file_name().unwrap_or_default().to_string_lossy()).strong())
                        .truncate(),
                )
                .on_hover_text(path.display().to_string());
                let mut summary = format_size(size);
                if let Some(details) = &self.details {
                    if let Some((w, h)) = details.dimensions {
                        summary.push_str(&format!(" · {w} × {h}"));
                    }
                    if !media::is_photo(path) {
                        summary.push_str(tr!(" · видео", " · video"));
                    }
                    ui.small(summary).on_hover_text(trf!("{} байт", "{} bytes", size));
                    if let Some(t) = details.created {
                        ui.small(trf!("Создан: {}", "Created: {}", format_time(Some(t))));
                    }
                    if let Some(t) = details.modified {
                        ui.small(trf!("Изменён: {}", "Modified: {}", format_time(Some(t))));
                    }
                    if let Some(date) = &details.capture.date_taken {
                        ui.small(trf!("Дата съёмки: {date}", "Date taken: {date}"));
                    }
                    if let Some(camera) = &details.capture.camera {
                        ui.add(egui::Label::new(RichText::new(camera).small()).truncate()).on_hover_text(camera);
                    }
                    if let Some(error) = &details.error {
                        ui.small(tr!("Предпросмотр недоступен", "Preview unavailable")).on_hover_text(error);
                    }
                } else {
                    ui.small(summary);
                    super::busy_indicator(ui);
                }
            });
        });
        enlarge
    }
}
