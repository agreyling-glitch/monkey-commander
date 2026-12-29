//! Background viewer for text, photos, and Commodore cartridges, including ZIP members.
mod crt;
pub(super) mod hex;
pub(super) mod koala;
pub(super) mod sid;
pub(super) mod disk;
use monkey_commander_infra::d64::DiskFormat;

use super::*;
use monkey_commander_domain::kind::is_heif_extension;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

pub(super) enum Content {
    Text(String),
    Photo {
        pixels: egui::ColorImage,
        dimensions: (u32, u32),
    },
}

#[derive(Default)]
pub(super) struct CaptureInfo {
    pub(super) date_taken: Option<String>,
    pub(super) camera: Option<String>,
}

impl CaptureInfo {
    fn read(data: &[u8]) -> Self {
        let Ok(exif) = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(data)) else {
            return Self::default();
        };
        let field = |tag| {
            let exif::Value::Ascii(values) = &exif.get_field(tag, exif::In::PRIMARY)?.value else { return None };
            let value = std::str::from_utf8(values.first()?).ok()?.trim();
            (!value.is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)).then(|| value.to_owned())
        };
        let camera = match (field(exif::Tag::Make), field(exif::Tag::Model)) {
            (Some(make), Some(model)) if !model.to_lowercase().starts_with(&make.to_lowercase()) => Some(format!("{make} {model}")),
            (make, model) => model.or(make),
        };
        Self { date_taken: field(exif::Tag::DateTimeOriginal), camera }
    }
}

// Quick View and thumbnails share Content. F3 also has a structured cartridge view.
enum Document {
    File(Content),
    Hex(Vec<u8>),
    Cartridge(crt::Cartridge),
    Disk(disk::ProgramDisk),
}

fn load_document(
    path: &Path,
    cancel: &AtomicBool,
    duplicate: bool,
) -> Result<(Document, String), Box<dyn std::error::Error>> {
    let ext = path.extension().unwrap_or_default();
    if koala::picture(path) || ["prg", "usr", "bin"].iter().any(|kind| ext.eq_ignore_ascii_case(kind)) {
        let (bytes, info) = hex::load(path, cancel, ext.eq_ignore_ascii_case("prg"))?;
        return Ok((Document::Hex(bytes), info));
    }
    if ext.eq_ignore_ascii_case("sid") {
        let (text, info) = sid::load(path, cancel)?;
        return Ok((Document::File(Content::Text(text)), info));
    }
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("crt")) {
        let cart = crt::load(path, cancel)?;
        let info = format!("{} · CRT · {}", cart.machine, format_size(cart.file_size));
        return Ok((Document::Cartridge(cart), info));
    }
    if let Some(format) = DiskFormat::for_path(path) {
        let (disk, info) = disk::ProgramDisk::load(format, path, cancel)?;
        return Ok((Document::Disk(disk), info));
    }
    let (content, info) = if monkey_commander_domain::paths::is_tapecart(path) {
        disk::load_tapecart(path)?
    } else if !is_photo_extension(&ext.to_string_lossy().to_ascii_lowercase())
        && monkey_commander_infra::archive::is_d64_member(path)
    {
        let (bytes, total) = monkey_commander_infra::archive::read(path, hex::LIMIT, true, cancel)?;
        return Ok(disk_member_preview(bytes, total));
    } else if duplicate {
        let (content, info, _) = load_with_capture(path, cancel, 4096)?;
        (content, info)
    } else {
        load(path, cancel, 4096)?
    };
    Ok((Document::File(content), info))
}

fn disk_member_preview(bytes: Vec<u8>, total: u64) -> (Document, String) {
    let truncated = total > bytes.len() as u64;
    let mut info = format_size(total);
    if truncated {
        info.push_str(tr!(" · показано начало", " · showing the beginning"));
    }
    match preview_text(&bytes, truncated) {
        Ok(text) => (Document::File(Content::Text(text.to_owned())), info),
        Err(_) => (Document::Hex(bytes), info),
    }
}

pub(super) struct Preview {
    path: PathBuf,
    rx: Receiver<Result<(Document, String), String>>,
    disk: Option<disk::ProgramDisk>,
    tool: Option<disk_tools::Page>,
    target: usize,
    drive_b: bool,
    run_slot: Option<usize>,
    cartridge: Option<crt::Cartridge>,
    hex: Option<Vec<u8>>,
    hex_navigation: hex::Navigation,
    picture: koala::View,
    cancel: Arc<AtomicBool>,
    text: Option<String>,
    texture: Option<egui::TextureHandle>,
    info: String,
    loading: bool,
    error: Option<String>,
    fit: bool,
    zoom: f32,
}

impl MonkeyCommanderApp {
    pub(super) fn preview_ui(&mut self, ctx: &egui::Context, viewer: &mut Preview, esc: bool) -> bool {
        viewer.poll(ctx);
        if let Some(bytes)=viewer.hex.as_deref()
            && (koala::picture(&viewer.path) || (koala::program(&viewer.path)
                && (bytes.len()==koala::SIZE || viewer.picture.from_browser))) {
            let path = &viewer.path;
            let panel=self.ap_ref();
            let current=panel.current().is_some_and(|e| &e.path==path);
            let result=viewer.picture.full(ctx,path,bytes,&mut viewer.hex_navigation,panel,current);
            if esc || ctx.input(|i| i.key_pressed(Key::F3)||i.key_pressed(Key::F10)){return false}
            match result{
                koala::Event::Close=>return false,
                koala::Event::Quick if current=>{
                    let q=self.quick_view.get_or_insert_with(||quickview::QuickView::new(ctx,1-self.active));
                    q.show_picture(path,viewer.picture.selection());
                    return false;
                }
                koala::Event::Select(index)=>{
                    self.ap().set_cursor(index);
                    if let Some(e)=self.ap_ref().current(){
                        *viewer=Preview::new(e.path.clone());
                        viewer.picture.from_browser=true;
                    }
                }
                _=>{}
            }
            return true;
        }
        let targets = self.ultimate_targets(None);
        let keep = viewer.show_with_targets(ctx, esc, &targets);
        if let Some(page) = viewer.tool.take() {
            self.open_disk_tools(page, Some((&viewer.path, viewer.disk.as_ref())), None);
            return false;
        }
        if keep && let (Some(slot), Some(disk), Some(target)) =
            (viewer.run_slot.take(), &viewer.disk, targets.get(viewer.target))
        {
            use monkey_commander_infra::ultimate::Drive;
            let drive = if viewer.drive_b { Drive::B } else { Drive::A };
            self.launch_d64(ctx, target.clone(), drive, viewer.path.clone(), disk.bytes.clone(), Some(slot));
        }
        keep
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Preview {
    pub(super) fn from_quick_picture(path: PathBuf, choice: koala::Selection) -> Self {
        let mut viewer=Self::new(path);
        viewer.picture.select(choice);
        viewer.picture.from_browser=true;
        viewer
    }
    pub(super) fn new(path: PathBuf) -> Self {
        Self::start(path, false)
    }

    pub(super) fn for_duplicate(path: PathBuf) -> Self {
        Self::start(path, true)
    }

    fn start(path: PathBuf, duplicate: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let file = path.clone();
        let spawned = std::thread::Builder::new()
            .name("monkey-commander-preview".into())
            .spawn(move || {
                let result = load_document(&file, &flag, duplicate).map_err(|e| e.to_string());
                if !flag.load(Ordering::Relaxed) {
                    let _ = tx.send(result);
                }
            });
        let error = spawned.err().map(|e| e.to_string());
        let loading = error.is_none();
        Self {
            path,
            rx,
            cancel,
            text: None,
            disk: None, tool: None, target: 0, drive_b: false, run_slot: None,
            cartridge: None,
            hex: None,
            hex_navigation: hex::Navigation::default(),
            picture: koala::View::default(),
            texture: None,
            info: String::new(),
            loading,
            error,
            fit: true,
            zoom: 1.0,
        }
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, esc: bool) -> bool {
        self.show_with_targets(ctx, esc, &[])
    }

    fn poll(&mut self, ctx:&egui::Context) {
        if self.loading {
            match self.rx.try_recv() {
                Ok(Ok((content, info))) => {
                    self.info = info;
                    match content {
                        Document::Disk(disk) => self.disk = Some(disk),
                        Document::Hex(bytes) => self.hex = Some(bytes),
                        Document::Cartridge(cart) => self.cartridge = Some(cart),
                        Document::File(Content::Text(text)) => self.text = Some(text),
                        Document::File(Content::Photo { pixels, dimensions }) => {
                            self.info =
                                format!("{} × {} · {}", dimensions.0, dimensions.1, self.info);
                            self.texture = Some(ctx.load_texture(
                                "photo-preview",
                                pixels,
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                    }
                    self.loading = false;
                }
                Ok(Err(e)) => {
                    self.error = Some(e);
                    self.loading = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some(tr!("Просмотр прерван", "Preview was interrupted").into());
                    self.loading = false;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(40)),
            }
        }
    }
    fn show_with_targets(&mut self, ctx: &egui::Context, esc: bool, targets: &[remote::UltimateTarget]) -> bool {
        self.poll(ctx);
        let mut close = esc || ctx.input(|i| i.key_pressed(Key::F3) || i.key_pressed(Key::F10));
        let screen = ctx.content_rect();
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let width = (screen.width() * 0.85).min(1200.0);
        dialog(ctx, "viewer", width, |ui| {
            dialog_header(ui, Glyph::Eye, BLUE(), &name, Some(&self.info));
            if self.loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr!("Загрузка…", "Loading…"));
                });
                ui.add_space(80.0);
            } else if let Some(error) = &self.error {
                ui.colored_label(RED, error);
                if DiskFormat::for_path(&self.path).is_some() && ui.button("Check disk…").clicked() {
                    self.tool = Some(disk_tools::Page::Check);
                }
            } else if let Some(disk) = &mut self.disk {
                ui.horizontal_wrapped(|ui| {
                    use disk_tools::Page;
                    for (name, page) in [("Check disk", Page::Check), ("Compare with other pane", Page::Compare),
                        ("BASIC & hex", Page::Preview), ("Save listing…", Page::Listing)] {
                        if ui.button(name).clicked() { self.tool = Some(page); }
                    }
                    if disk_tools::edit_button(ui, &self.path, false, false) {
                        self.tool = Some(Page::EditCopy);
                    }
                    if disk_tools::recover_button(ui, &self.path, false) {
                        self.tool = Some(Page::Recover);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if let Some(target) = targets.get(self.target) {
                        egui::ComboBox::from_id_salt("disk-target").selected_text(ultimate::target_label(target))
                            .show_ui(ui, |ui| {
                                for (i, item) in targets.iter().enumerate() {
                                    ui.selectable_value(&mut self.target, i, ultimate::target_label(item));
                                }
                            });
                        ui.selectable_value(&mut self.drive_b, false, tr!("Диск A", "Drive A"));
                        ui.selectable_value(&mut self.drive_b, true, tr!("Диск B", "Drive B"));
                        ui.weak(tr!("Только чтение", "Read-only"));
                    } else {
                        ui.weak(tr!("Подключите Ultimate для запуска программ.", "Connect an Ultimate to run programs."));
                    }
                });
                self.run_slot = disk.show(ui, (screen.height() * 0.56 - 32.).max(90.), targets.get(self.target).is_some());
            } else if let Some(bytes) = &self.hex {
                let prg = self.path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("prg"));
                if prg && bytes.len()!=koala::SIZE {
                    ui.add_enabled(false,egui::Button::new("View as Koala")).on_disabled_hover_text(koala::size_error(&self.path,bytes.len()));
                }
                hex::show(ui, bytes, prg, &mut self.hex_navigation, screen.height() * 0.62);
            } else if let Some(cart) = &self.cartridge {
                cart.show(ui, screen.height());
            } else if let Some(texture) = &self.texture {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.fit, true, tr!("Вписать", "Fit"));
                    if ui
                        .selectable_label(!self.fit && self.zoom == 1.0, "100%")
                        .clicked()
                    {
                        self.fit = false;
                        self.zoom = 1.0;
                    }
                    if ui.button("−").clicked() {
                        self.fit = false;
                        self.zoom = (self.zoom / 1.25).max(0.1);
                    }
                    if ui.button("+").clicked() {
                        self.fit = false;
                        self.zoom = (self.zoom * 1.25).min(4.0);
                    }
                });
                let available = vec2(
                    ui.available_width().max(1.0),
                    (screen.height() * 0.58).max(80.0),
                );
                let native = texture.size_vec2();
                let size = if self.fit {
                    native
                        * (available.x / native.x)
                            .min(available.y / native.y)
                            .min(1.0)
                } else {
                    native * self.zoom
                };
                egui::Frame::NONE
                    .fill(INPUT_BG())
                    .corner_radius(rad(8.0))
                    .show(ui, |ui| {
                        egui::ScrollArea::both()
                            .id_salt("photo-scroll")
                            .max_height(available.y)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.add(egui::Image::new((texture.id(), size)));
                            });
                    });
            } else if let Some(text) = &self.text {
                egui::ScrollArea::both()
                    .id_salt("text-preview")
                    .max_height(screen.height() * 0.62)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut value = text.as_str();
                        ui.add(
                            egui::TextEdit::multiline(&mut value)
                                .font(if DiskFormat::for_path(&self.path).is_some() { disk_mono(13.0) } else { mono(13.0) })
                                .desired_width(f32::INFINITY)
                                .frame(egui::Frame::NONE),
                        );
                    });
            }
            ui.add_space(12.0);
            buttons_row(ui, |ui| {
                if btn(ui, tr!("Закрыть", "Close"), BLUE(), Color32::WHITE).clicked() {
                    close = true;
                }
                ui.label(
                    RichText::new(tr!("F3 / Esc — закрыть", "F3 / Esc — close"))
                        .color(MUTED())
                        .size(12.5),
                );
            });
        });
        !close
    }
}

/// Read and decode `path`; photos larger than `max_side` px are scaled down.
pub(super) fn load(
    path: &std::path::Path,
    cancel: &AtomicBool,
    max_side: u32,
) -> Result<(Content, String), Box<dyn std::error::Error>> {
    load_inner(path, cancel, max_side, None)
}

pub(super) fn load_with_capture(
    path: &Path,
    cancel: &AtomicBool,
    max_side: u32,
) -> Result<(Content, String, CaptureInfo), Box<dyn std::error::Error>> {
    let mut capture = CaptureInfo::default();
    let (content, info) = load_inner(path, cancel, max_side, Some(&mut capture))?;
    Ok((content, info, capture))
}

fn load_inner(
    path: &Path,
    cancel: &AtomicBool,
    max_side: u32,
    capture: Option<&mut CaptureInfo>,
) -> Result<(Content, String), Box<dyn std::error::Error>> {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let native = is_photo_extension(&ext);
    let photo = native || (capture.is_some() && monkey_commander_infra::duplicates::is_photo(path));
    if !photo && !is_text_extension(&ext) {
        return Err(unsupported_text_preview().into());
    }
    let limit = if photo { 64 * 1024 * 1024 } else { 512 * 1024 };
    let (data, total) = if monkey_commander_domain::remote::is_remote(path) {
        // Some servers do not report a size. Read one extra byte to detect a truncated photo.
        monkey_commander_infra::xfer::read_limited(path, limit + usize::from(photo))?
    } else {
        monkey_commander_infra::archive::read(path, limit, !photo, cancel)?
    };
    if cancel.load(Ordering::Relaxed) {
        return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
    }
    if photo {
        if total > limit as u64 || data.len() > limit {
            return Err(tr!("Файл слишком большой для просмотра", "File is too large to preview").into());
        }
        if let Some(capture) = capture {
            *capture = CaptureInfo::read(&data);
        }
        let (image, dimensions) = if native {
            let image = decode_photo(&ext, data)?;
            let dimensions = (image.width(), image.height());
            let reduced = dimensions.0 > max_side || dimensions.1 > max_side;
            (if reduced { image.thumbnail(max_side, max_side) } else { image }, dimensions)
        } else {
            #[cfg(windows)]
            {
                let (pixels, dimensions) = monkey_commander_infra::codec_preview::decode(&data, max_side)?;
                (image::DynamicImage::ImageRgba8(pixels), dimensions)
            }
            #[cfg(not(windows))]
            return Err(unsupported_text_preview().into());
        };
        if cancel.load(Ordering::Relaxed) {
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
        }
        let rgba = image.into_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            rgba.as_raw(),
        );
        let info = format!(
            "{}{}",
            format_size(total),
            if dimensions.0.max(dimensions.1) > max_side && max_side >= 4096 {
                tr!(" · уменьшено до 4096 px", " · reduced to 4096 px")
            } else {
                ""
            }
        );
        Ok((Content::Photo { pixels, dimensions }, info))
    } else {
        let text = preview_text(&data, total > data.len() as u64)?;
        let info = format!(
            "{} · {}{}",
            format_size(total),
            tr!("текст", "text"),
            if total > limit as u64 {
                tr!(" · показано начало", " · showing the beginning")
            } else {
                ""
            }
        );
        Ok((Content::Text(text.to_owned()), info))
    }
}

pub(super) fn decode_photo(ext: &str, data: Vec<u8>) -> image::ImageResult<image::DynamicImage> {
    use image::ImageDecoder;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    if is_heif_extension(ext) {
        return monkey_commander_infra::heif::decode(&data, &limits);
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format()?;
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation().ok();
    let mut image = image::DynamicImage::from_decoder(decoder)?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Ok(image)
}

fn unsupported_text_preview() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        tr!(
            "Невозможно показать файл как текст: нетекстовый или неподдерживаемый формат",
            "Cannot preview this file as text: non-text or unsupported format"
        ),
    )
}

pub(super) fn is_photo_extension(ext: &str) -> bool {
    is_heif_extension(ext)
        || matches!(ext, "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "ico" | "tif" | "tiff")
}

pub(super) fn is_text_extension(ext: &str) -> bool {
    matches!(
        ext,
        "" | "txt"
            | "text"
            | "log"
            | "md"
            | "markdown"
            | "rst"
            | "csv"
            | "tsv"
            | "json"
            | "jsonl"
            | "xml"
            | "html"
            | "htm"
            | "svg"
            | "css"
            | "scss"
            | "sass"
            | "less"
            | "yaml"
            | "yml"
            | "toml"
            | "ini"
            | "cfg"
            | "conf"
            | "config"
            | "properties"
            | "env"
            | "gitignore"
            | "gitattributes"
            | "editorconfig"
            | "rs"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cc"
            | "cxx"
            | "cs"
            | "java"
            | "kt"
            | "kts"
            | "go"
            | "py"
            | "pyw"
            | "rb"
            | "php"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "vue"
            | "svelte"
            | "sh"
            | "bash"
            | "zsh"
            | "fish"
            | "ps1"
            | "psm1"
            | "psd1"
            | "bat"
            | "cmd"
            | "sql"
            | "lua"
            | "r"
            | "swift"
            | "dart"
            | "ex"
            | "exs"
            | "erl"
            | "hrl"
            | "hs"
            | "pl"
            | "pm"
            | "cmake"
            | "mk"
            | "gradle"
            | "tex"
            | "bib"
            | "srt"
            | "vtt"
            | "diff"
            | "patch"
            | "lock"
    )
}

fn preview_text(data: &[u8], truncated: bool) -> std::io::Result<&str> {
    let text = match std::str::from_utf8(data) {
        Ok(text) => text,
        // A bounded read may split the last UTF-8 character.
        Err(error) if truncated && error.error_len().is_none() => {
            std::str::from_utf8(&data[..error.valid_up_to()])
                .map_err(|_| unsupported_text_preview())?
        }
        Err(_) => return Err(unsupported_text_preview()),
    };
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}'))
    {
        return Err(unsupported_text_preview());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_preview_shows_capture_information_from_the_selected_heic() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/infra/tests/fixtures/apple");
        let cancel = AtomicBool::new(false);
        let (image, _, capture) = load_with_capture(&root.join("capture-metadata.heic"), &cancel, 256).unwrap();
        assert!(matches!(image, Content::Photo { dimensions: (32, 64), .. }));
        assert_eq!(capture.camera.as_deref(), Some("Monkey Commander test Synthetic camera"));
        assert_eq!(capture.date_taken.as_deref(), Some("2024:06:15 12:34:56"));
        let (_, _, untagged) = load_with_capture(&root.join("colors.heic"), &cancel, 256).unwrap();
        assert!(untagged.camera.is_none() && untagged.date_taken.is_none());
    }

    #[test]
    fn previews_photos_from_disk_and_zip_and_reports_invalid_images() {
        let root = std::env::temp_dir().join(format!("monkey-commander-preview-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("photo.png");
        image::RgbaImage::from_pixel(32, 16, image::Rgba([10, 20, 30, 255]))
            .save(&path)
            .unwrap();
        let cancel = AtomicBool::new(false);
        match load(&path, &cancel, 4096).unwrap().0 {
            Content::Photo { pixels, dimensions } => {
                assert_eq!(dimensions, (32, 16));
                assert_eq!(pixels.size, [32, 16]);
            }
            _ => panic!("expected photo"),
        }
        let archive = root.join("photos.zip");
        let mut writer = monkey_commander_infra::zip::ZipWriter::create(&archive).unwrap();
        writer
            .add_file(
                "photos/photo.png",
                &mut fs::File::open(&path).unwrap(),
                None,
                |_| Ok(()),
            )
            .unwrap();
        writer.finish().unwrap();
        assert!(matches!(
            load(&archive.join("photos/photo.png"), &cancel, 4096).unwrap().0,
            Content::Photo {
                dimensions: (32, 16),
                ..
            }
        ));
        fs::write(&path, b"invalid image").unwrap();
        assert!(load(&path, &cancel, 4096).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn previews_heif_stills_from_disk_and_zip() {
        let root = std::env::temp_dir().join(format!("monkey-commander-heif-view-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let fixture = include_bytes!("../../crates/infra/tests/fixtures/apple/colors.heic");
        let cancel = AtomicBool::new(false);
        for name in ["photo.HEIC", "photo.heif", "photo.hif"] {
            let path = root.join(name);
            fs::write(&path, fixture).unwrap();
            let Content::Photo { pixels, dimensions } = load(&path, &cancel, 4096).unwrap().0 else {
                panic!("expected a photo for {name}");
            };
            assert_eq!(dimensions, (64, 32));
            assert_eq!(pixels.size, [64, 32]);
            let left = pixels[(10, 10)];
            let right = pixels[(50, 10)];
            assert!(left.r() > 180 && left.b() < 80 && right.r() < 80 && right.b() > 180);
        }
        let archive = root.join("photos.zip");
        let mut writer = monkey_commander_infra::zip::ZipWriter::create(&archive).unwrap();
        // This 10-bit picture has two tiles and a 90-degree rotation in the HEIF container.
        let rotated = include_bytes!("../../crates/infra/tests/fixtures/apple/rotated-grid.heic");
        writer.add_file("photo.HEIC", &mut &rotated[..], None, |_| Ok(())).unwrap();
        writer.finish().unwrap();
        let Content::Photo { pixels, dimensions } = load(&archive.join("photo.HEIC"), &cancel, 16).unwrap().0 else {
            panic!("expected a photo from the ZIP");
        };
        assert_eq!(dimensions, (64, 128));
        assert_eq!(pixels.size, [8, 16]);
        assert!(pixels[(4, 2)].r() > 180 && pixels[(4, 13)].b() > 180);
        let path = root.join("invalid.heic");
        fs::write(&path, b"invalid image").unwrap();
        assert!(load(&path, &cancel, 4096).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn previews_tiff_exports_with_either_extension() {
        let root = std::env::temp_dir().join(format!("monkey-commander-tiff-view-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let source = image::RgbaImage::from_pixel(16, 8, image::Rgba([15, 75, 155, 255]));
        for name in ["photo.tif", "photo.TIFF"] {
            let path = root.join(name);
            source.save_with_format(&path, image::ImageFormat::Tiff).unwrap();
            let Content::Photo { pixels, dimensions } = load(&path, &AtomicBool::new(false), 8).unwrap().0 else {
                panic!("expected a photo for {name}");
            };
            assert_eq!(dimensions, (16, 8));
            assert_eq!(pixels.size, [8, 4]);
            assert_eq!(pixels[(0, 0)].to_array(), [15, 75, 155, 255]);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disk_members_use_text_or_hex_based_on_contents() {
        assert!(matches!(disk_member_preview(b"README".to_vec(), 6).0,
            Document::File(Content::Text(text)) if text == "README"));
        assert!(matches!(disk_member_preview(vec![0, 65], 2).0,
            Document::Hex(bytes) if bytes == [0, 65]));
    }

    #[test]
    fn text_binary_and_cancelled_previews() {
        let path =
            std::env::temp_dir().join(format!("monkey-commander-preview-text-{}.txt", std::process::id()));
        let cancel = AtomicBool::new(false);
        fs::write(&path, "Текст").unwrap();
        assert!(matches!(load(&path, &cancel, 4096).unwrap().0, Content::Text(text) if text == "Текст"));
        fs::write(&path, b"\0abc").unwrap();
        assert!(load(&path, &cancel, 4096).is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(load(&path, &cancel, 4096).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn rejects_archives_and_unsupported_files_on_disk_and_in_zip() {
        let root =
            std::env::temp_dir().join(format!("monkey-commander-preview-types-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let cancel = AtomicBool::new(false);
        for name in [
            "archive.ZIP",
            "archive.7z",
            "archive.tar",
            "document.pdf",
            "document.docx",
            "app.exe",
            "music.mp3",
            "unknown.xyz",
        ] {
            let path = root.join(name);
            // Unsupported formats must be rejected even with text-like or empty content.
            fs::write(&path, b"plain text").unwrap();
            assert!(load(&path, &cancel, 4096).is_err(), "{name}");
        }
        let archive = root.join("files.zip");
        let mut writer = monkey_commander_infra::zip::ZipWriter::create(&archive).unwrap();
        for (name, data) in [
            ("nested.zip", b"plain text".as_slice()),
            ("binary.txt", b"abc\0def".as_slice()),
            ("readme.txt", "Текст".as_bytes()),
        ] {
            writer
                .add_file(name, &mut std::io::Cursor::new(data), None, |_| Ok(()))
                .unwrap();
        }
        writer.finish().unwrap();
        assert!(load(&archive, &cancel, 4096).is_err());
        assert!(load(&archive.join("nested.zip"), &cancel, 4096).is_err());
        assert!(load(&archive.join("binary.txt"), &cancel, 4096).is_err());
        assert!(
            matches!(load(&archive.join("readme.txt"), &cancel, 4096).unwrap().0, Content::Text(text) if text == "Текст")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn validates_all_text_bytes_and_handles_utf8_at_preview_limit() {
        assert_eq!(
            preview_text("Текст\n\t".as_bytes(), false).unwrap(),
            "Текст\n\t"
        );
        assert_eq!(preview_text(b"", false).unwrap(), "");
        assert!(preview_text(b"text\xff", false).is_err());
        assert!(preview_text(b"text\x01", false).is_err());
        let mut data = vec![b'a'; 8192];
        data.push(0);
        assert!(preview_text(&data, false).is_err());
        assert_eq!(preview_text(b"text\xd0", true).unwrap(), "text");
        assert!(preview_text(b"text\xd0", false).is_err());
        assert!(preview_text(b"text\xff", true).is_err());
    }
}
