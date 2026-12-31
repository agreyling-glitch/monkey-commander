use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use super::*;
use monkey_commander_infra::ultimate::{VideoStandardGuard, recording::{Picture, Recording, Resolution}};

pub(super) struct Active {
    pub path: PathBuf,
    pub recording: Recording,
    _standard: VideoStandardGuard,
}

pub(super) fn movie_picture(p: config::LivePicture) -> Picture {
    Picture { palette: p.colours(), hide_border: p.hide_border, sharp: p.sharp_bilinear,
        crt: p.crt, effects: p.effects, scanlines: p.scanlines, brightness: p.brightness, contrast: p.contrast, saturation: p.saturation }
}

pub(super) fn settings(ui: &mut Ui, prefs: &mut config::LiveCapture) {
    menu_style(ui, 255.);
    let options = &mut prefs.recording;
    menubar::group_heading(ui, tr!("Источник видео", "Video source"));
    for (displayed, label) in [(false, tr!("Исходное изображение C64", "Original C64 output")),
        (true, tr!("Как на экране", "As displayed"))] {
        if live_option(ui, Glyph::Video, label, options.displayed == displayed, true, "").clicked() {
            options.displayed = displayed;
        }
    }
    menu_sep(ui);
    menubar::group_heading(ui, tr!("Источник звука", "Audio source"));
    for (heard, label) in [(false, tr!("Исходный стереозвук", "Original stereo")),
        (true, tr!("Как на ПК", "As heard"))] {
        if live_option(ui, Glyph::Music, label, options.heard == heard, true, "").clicked() {
            options.heard = heard;
        }
    }
    menu_sep(ui);
    menubar::group_heading(ui, tr!("Разрешение записи", "Output resolution"));
    for resolution in Resolution::ALL {
        let label = match resolution {
            Resolution::Native => tr!("Исходное", "Native"),
            Resolution::Hd => "720p", Resolution::FullHd => "1080p",
            Resolution::Qhd => "1440p", Resolution::Uhd => "4K",
        };
        let size = resolution.size().map(|[w,h]| format!("{w} × {h}")).unwrap_or_default();
        if live_option(ui, Glyph::Image, label, options.resolution == resolution, true, &size).clicked() {
            options.resolution = resolution;
        }
    }
    menu_sep(ui);
    if live_option(ui, Glyph::Music, tr!("Сохранять стерео WAV без потерь", "Save lossless stereo WAV"), prefs.lossless_audio, true, "")
        .on_hover_text(tr!("Исходный 16-битный звук без регулировок ПК для записей и повторов", "Original 16-bit stereo before PC controls for recordings and replays")).clicked() {
        prefs.lossless_audio = !prefs.lossless_audio;
    }
    // Keep the submenu height stable when changing sources or output size.
    // Repositioning a tall flyout under the pointer can dismiss it mid-selection.
    let hint = if options.resolution != Resolution::Native {
        tr!("Видео кодируется после остановки. Нужно около 180 МБ/мин.", "Video encodes after Stop. Allow about 180 MB/min of temporary space.")
    } else {
        tr!("Для эффекта ЭЛТ и строк растра выберите 720p или выше.", "Choose 720p or higher for scanlines and CRT effects.")
    };
    ui.weak(hint);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FolderPurpose {
    Screenshots,
    Recording,
    Replay,
}

impl LiveScreen {
    pub(super) fn choose_capture_folder(&mut self, ctx: &egui::Context, prefs: &config::LiveCapture, purpose: FolderPurpose) {
        if self.folder_picker.is_some() { return; }
        self.release_keyboard();
        #[cfg(windows)]
        let owner = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() as isize };
        #[cfg(not(windows))]
        let owner = 0;
        let title = match purpose {
            FolderPurpose::Recording => tr!("Папка для записи", "Choose a recording folder"),
            FolderPurpose::Screenshots => tr!("Выберите папку для снимков", "Choose a folder for screen shots"),
            FolderPurpose::Replay => tr!("Папка для повторов", "Choose a replay folder"),
        };
        let start = prefs.folder.as_deref().unwrap_or(Path::new(""));
        self.folder_picker = Some((purpose, FolderPicker::open(ctx, owner, start, title)));
    }

    pub(super) fn poll_capture_folder(&mut self, prefs: &mut config::LiveCapture, size: [usize; 2], ready: bool) {
        let Some((purpose, picker)) = &self.folder_picker else { return };
        let Some(result) = picker.poll() else { return };
        let purpose = *purpose;
        self.folder_picker = None;
        let folder = match result {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => {
                self.capture_message = Some(error);
                return;
            }
        };
        if purpose != FolderPurpose::Screenshots && !ready {
            self.capture_message = Some(tr!("Поток видео или звука недоступен", "Video or audio stream unavailable").into());
            return;
        }
        match purpose {
            FolderPurpose::Recording => self.record_to(folder, prefs, size),
            FolderPurpose::Screenshots | FolderPurpose::Replay => {
                prefs.folder = Some(folder);
                prefs.enabled = true;
                if purpose == FolderPurpose::Replay { self.enable_replay(); }
            }
        }
    }

    pub(super) fn start_recording(&mut self, ctx: &egui::Context, prefs: &config::LiveCapture, size: [usize; 2]) {
        if let Some(folder) = prefs.folder.clone().filter(|_| prefs.enabled) {
            self.release_keyboard();
            self.record_to(folder, prefs, size);
            return;
        }
        #[cfg(any(windows, target_os = "linux"))]
        self.choose_capture_folder(ctx, prefs, FolderPurpose::Recording);
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = ctx;
            self.release_keyboard();
            if let Ok(folder) = std::env::current_dir() { self.record_to(folder, prefs, size); }
        }
    }

    fn record_to(&mut self, folder: PathBuf, prefs: &config::LiveCapture, size: [usize; 2]) {
        let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
        let extension = if cfg!(windows) { "mp4" } else { "mkv" };
        let path = folder.join(format!("C64_{time}.{extension}"));
        if let Ok(session) = &self.session {
            let started = self.control_target.client.hold_video_standard().and_then(|guard| {
                let recording = session.start_recording(&path, size, prefs.lossless_audio, prefs.recording, movie_picture(self.picture))?;
                Ok(Active { path, recording, _standard: guard })
            });
            match started {
                Ok(active) => {
                    self.recording = Some(active);
                    self.capture_message = None;
                }
                Err(e) => self.capture_message = Some(trf!("Ошибка записи: {e}", "Recording failed: {e}")),
            }
        }
    }

    pub(super) fn finish_recording(&mut self) {
        if let Some(mut active) = self.recording.take() {
            if let Ok(session) = &self.session { session.detach_recording(); }
            active.recording.stop();
            self.finishing = Some((active.path, active.recording));
        }
    }

    pub(super) fn update_recording_picture(&self) {
        if let Some(active) = &self.recording {
            active.recording.set_picture(movie_picture(self.picture));
        }
    }

    pub(super) fn poll_recording(&mut self) {
        if self.finishing.as_ref().is_some_and(|(_, rec)| rec.finalized()) {
            let (path, recording) = self.finishing.take().unwrap();
            self.capture_message = Some(match recording.finish() {
                Ok(()) => trf!("Запись сохранена: {}", "Recording saved to {}", path.display()),
                Err(e) => trf!("Ошибка записи: {e}", "Recording failed: {e}"),
            });
        }
    }

    pub(super) fn toggle_capture_folder(&mut self, ctx: &egui::Context, prefs: &mut config::LiveCapture) {
        if prefs.enabled {
            prefs.enabled = false;
        } else {
            self.choose_capture_folder(ctx, prefs, FolderPurpose::Screenshots);
        }
    }

    pub(super) fn finish_capture(&mut self, ctx: &egui::Context, folder: Option<PathBuf>, image: egui::ColorImage) {
        let png = match encode_png(&image) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.capture_message = Some(trf!("Ошибка снимка: {e}", "Screen shot failed: {e}"));
                return;
            }
        };
        #[cfg(windows)]
        let copied = {
            let _ = ctx;
            let hwnd = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() };
            monkey_commander_infra::clipboard::write_picture(hwnd as isize, &png, &bitmap_dib(&image))
        };
        #[cfg(not(windows))]
        let copied: Result<(), String> = { ctx.copy_image(image); Ok(()) };

        let mut message = match copied {
            Ok(()) => tr!("Снимок скопирован", "Screen shot copied").to_owned(),
            Err(e) => trf!("Ошибка буфера обмена: {e}", "Clipboard copy failed: {e}"),
        };
        if let Some(folder) = folder {
            let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
            let path = folder.join(format!("C64_{time}.png"));
            message.push_str(". ");
            message.push_str(&match monkey_commander_infra::write_new_file(&path, &png) {
                Ok(()) => trf!("Снимок сохранён: {}", "Saved to {}", path.display()),
                Err(e) => trf!("Ошибка сохранения: {e}", "Could not save PNG: {e}"),
            });
        }
        self.capture_message = Some(message);
    }
}

// A top-down 32-bit Windows DIB. The rendered C64 frame is opaque.
#[cfg(windows)]
fn bitmap_dib(image: &egui::ColorImage) -> Vec<u8> {
    let mut dib = Vec::with_capacity(40 + image.pixels.len() * 4);
    dib.extend_from_slice(&40u32.to_le_bytes()); // BITMAPINFOHEADER
    dib.extend_from_slice(&(image.width() as i32).to_le_bytes());
    dib.extend_from_slice(&(-(image.height() as i32)).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.resize(40, 0); // BI_RGB, no palette
    for pixel in &image.pixels {
        dib.extend_from_slice(&[pixel.b(), pixel.g(), pixel.r(), 255]);
    }
    dib
}

pub(super) fn encode_png(image: &egui::ColorImage) -> image::ImageResult<Vec<u8>> {
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub)
        .write_image(image.as_raw(), image.width() as u32, image.height() as u32, ExtendedColorType::Rgba8)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_png_preserves_rendered_pixels_and_existing_files() {
        let path = std::env::temp_dir().join(format!("mc-capture-{}-{}.png",
            std::process::id(), chrono::Utc::now().timestamp_nanos_opt().unwrap()));
        let rgb = [25, 34, 152, 81, 0, 49];
        let frame = egui::ColorImage::from_rgb([1, 2], &rgb);
        let encoded = encode_png(&frame).unwrap();
        monkey_commander_infra::write_new_file(&path, &encoded).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), encoded);
        #[cfg(windows)]
        assert_eq!(&bitmap_dib(&frame)[40..], &[152, 34, 25, 255, 49, 0, 81, 255]);
        assert!(monkey_commander_infra::write_new_file(&path, b"existing file must survive").is_err());
        let png = image::open(&path).unwrap().into_rgb8();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(png.dimensions(), (1, 2));
        assert_eq!(png.as_raw(), &rgb);
    }
}
