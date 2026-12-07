use super::*;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

impl LiveScreen {
    pub(super) fn start_recording(&mut self, prefs: &config::LiveCapture, size: [usize; 2]) {
        self.release_keyboard();
        #[cfg(windows)]
        let owner = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() as isize };
        #[cfg(not(windows))]
        let owner = 0;
        let folder = prefs.folder.clone().filter(|_| prefs.enabled).or_else(|| {
            #[cfg(windows)]
            { monkey_commander_infra::pick::folder(owner, prefs.folder.as_deref().unwrap_or(Path::new("")), tr!("Папка для записи", "Choose a recording folder")) }
            #[cfg(not(windows))]
            { let _ = owner; std::env::current_dir().ok() }
        });
        let Some(folder) = folder else { return; };
        let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
        let extension = if cfg!(windows) { "mp4" } else { "mkv" };
        let path = folder.join(format!("C64_{time}.{extension}"));
        if let Ok(session) = &self.session {
            match session.start_recording(&path, size, prefs.lossless_audio) {
                Ok(recording) => {
                    self.recording = Some((path, recording));
                    self.capture_message = None;
                }
                Err(e) => self.capture_message = Some(trf!("Ошибка записи: {e}", "Recording failed: {e}")),
            }
        }
    }

    pub(super) fn finish_recording(&mut self) {
        if let Some((path, recording)) = self.recording.take() {
            if let Ok(session) = &self.session { session.detach_recording(); }
            self.capture_message = Some(match recording.finish() {
                Ok(()) => trf!("Запись сохранена: {}", "Recording saved to {}", path.display()),
                Err(e) => trf!("Ошибка записи: {e}", "Recording failed: {e}"),
            });
        }
    }

    pub(super) fn toggle_capture_folder(prefs: &mut config::LiveCapture) {
        if prefs.enabled {
            prefs.enabled = false;
            return;
        }
        #[cfg(windows)]
        let owner = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() as isize };
        #[cfg(not(windows))]
        let owner = 0;
        if let Some(folder) = monkey_commander_infra::pick::folder(
            owner, prefs.folder.as_deref().unwrap_or(Path::new("")), tr!("Выберите папку для снимков", "Choose a folder for screen shots"),
        ) {
            prefs.folder = Some(folder);
            prefs.enabled = true;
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
