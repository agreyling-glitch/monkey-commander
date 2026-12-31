//! Read-only Assembly64 catalogue browser.
use super::*;
mod catalogue;
mod view;
use monkey_commander_infra::{
    assembly64::{self as api, File, PAGE, Release},
    d64::DiskFormat,
    ultimate::{Drive, MediaAction, MediaSource},
};
use std::sync::mpsc;

enum Intent {
    Preview,
    Save(PathBuf),
    Send(remote::UltimateTarget, MediaAction),
    MountRun(remote::UltimateTarget, Drive),
}
enum Reply {
    Folder(Option<PathBuf>, Option<(Release, File)>),
    Image(egui::ColorImage),
    PreviewText(String),
    Disk(
        preview::disk::ProgramDisk,
        Option<(remote::UltimateTarget, Drive, PathBuf)>,
    ),
    Results(String, usize, Vec<Release>),
    Entries(Vec<File>),
    Save(PathBuf, PathBuf, Vec<u8>),
    Send(remote::UltimateTarget, MediaAction, PathBuf, Vec<u8>),
}

#[derive(Default)]
pub(super) struct Browser {
    connection: Option<Box<remote::ConnectDialog>>,
    term: String,
    catalogue: catalogue::Catalogue,
    sort: usize,
    rating: usize,
    period: usize,
    runnable: bool,
    save_name: String,
    image: Option<egui::TextureHandle>,
    query: String,
    offset: usize,
    results: Vec<Release>,
    favourites: bool,
    selected: Option<usize>,
    entries: Vec<File>,
    file: usize,
    preview: String,
    disk: Option<preview::disk::ProgramDisk>,
    status: String,
    error: bool,
    target: usize,
    drive_b: bool,
    folder: PathBuf,
    focus: bool,
    picker: Option<Arc<()>>,
    pending: Option<mpsc::Receiver<Result<Reply, String>>>,
}

// Favourites can reference retired collections or be opened while offline.
fn fallback_source(category: u16) -> String {
    match category {
        0 => "CSDb Games",
        1 => "CSDb Demos",
        2 => "CSDb C128",
        3 => "CSDb Graphics",
        4 => "CSDb Music",
        5 => "CSDb Magazines",
        6 => "CSDb BBS",
        7 => "CSDb Misc",
        8 => "CSDb Tools",
        9 => "CSDb Charts",
        10 => "CSDb EasyFlash",
        11 => "C64.org",
        12 => "C64Tapes",
        14 | 15 => "C64.com",
        16 => "GameBase64",
        17 => "SEUCK",
        18 => "HVSC Music",
        19 => "HVSC Games",
        20 => "HVSC Demos",
        21 => "HVSC Artists",
        22 => "Mayhem",
        23 | 24 => "Preservers",
        25 => "CSDb REU",
        33 => "OneLoad64",
        35 => "Ultimate Tape Archive",
        36..=40 => "Commodore",
        _ => return format!("Assembly64 #{category}"),
    }
    .into()
}

fn picture(path: &Path, data: Vec<u8>) -> Result<egui::ColorImage, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let image = preview::decode_photo(ext, data).map_err(|e| e.to_string())?;
    let image = if image.width().max(image.height()) > 1200 {
        image.thumbnail(1200, 1200)
    } else {
        image
    }
    .into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    ))
}

fn describe(path: &Path, bytes: &[u8]) -> Result<String, String> {
    if let Some(format) = DiskFormat::for_path(path) {
        let disk = format.directory(bytes)?;
        let mut lines = vec![format!("{}   {}   {}", disk.title, disk.id, disk.dos_type)];
        for e in disk.entries {
            lines.push(format!("{:4}  {:16}  {}", e.blocks, e.name, e.file_type));
        }
        if let Some(free) = disk.free_blocks {
            lines.push(format!("{free} BLOCKS FREE."));
        }
        return Ok(lines.join("\n"));
    }
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if ext == "sid" {
        return preview::sid::describe(bytes)
            .map(|(text, _)| text)
            .map_err(|e| e.to_string());
    }
    if matches!(ext.as_str(), "txt" | "nfo" | "asm" | "bas" | "md") {
        return Ok(String::from_utf8_lossy(&bytes[..bytes.len().min(16384)]).into_owned());
    }
    let mut lines = vec![];
    let bytes = if ext == "p00" {
        lines.push("PC64 P00".into());
        monkey_commander_infra::ultimate::p00_program(bytes)?
    } else {
        bytes
    };
    if matches!(ext.as_str(), "prg" | "p00") && bytes.len() >= 2 {
        lines.push(format!(
            "PRG  0x{:04X}   {} bytes",
            u16::from_le_bytes([bytes[0], bytes[1]]),
            bytes.len() - 2
        ));
    }
    for (n, row) in bytes.chunks(8).take(64).enumerate() {
        let hex = row
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(format!("{:04X}   {hex}", n * 8));
    }
    Ok(lines.join("\n"))
}

fn action_for(file: &File, drive_b: bool) -> Option<MediaAction> {
    let path = Path::new(file.basename().ok()?);
    let mut action = MediaAction::for_path(path)?;
    if let MediaAction::Mount { drive, .. } = &mut action
        && drive_b
    {
        *drive = Drive::B;
    }
    Some(action)
}

impl Browser {
    fn clear_files(&mut self) {
        self.selected = None;
        self.entries.clear();
        self.file = 0;
        self.preview.clear();
        self.disk = None;
        self.image = None;
        self.runnable = false;
    }
    fn start(
        &mut self,
        ctx: &egui::Context,
        task: impl FnOnce() -> Result<Reply, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.status.clear();
        self.error = false;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(task());
            ctx.request_repaint();
        });
    }
    fn choose_folder(
        &mut self,
        ctx: &egui::Context,
        owner: isize,
        download: Option<(Release, File)>,
    ) {
        let start = self.folder.clone();
        let title = tr!(
            "Assembly64 — Папка загрузки",
            "Assembly64 — Download folder"
        );
        let token = Arc::new(());
        let active = Arc::downgrade(&token);
        self.picker = Some(token);
        self.start(ctx, move || {
            let path = monkey_commander_infra::pick::explorer_folder(owner, &start, title, || {
                active.upgrade().is_some()
            })?;
            Ok(Reply::Folder(path, download))
        });
    }
    fn search(&mut self, ctx: &egui::Context, query: String, offset: usize) {
        self.start(ctx, move || {
            let results = api::search(&query, offset)?;
            Ok(Reply::Results(query, offset, results))
        });
    }
    fn select(&mut self, ctx: &egui::Context, index: usize, release: Release) {
        self.clear_files();
        self.selected = Some(index);
        self.start(ctx, move || api::files(&release).map(Reply::Entries));
    }
    fn fetch(&mut self, ctx: &egui::Context, release: Release, file: File, intent: Intent) {
        self.start(ctx, move || {
            let name = PathBuf::from(file.basename()?);
            let data = api::download(&release, &file)?;
            match intent {
                Intent::MountRun(target, drive) => Ok(Reply::Disk(
                    preview::disk::ProgramDisk::parse(data)?,
                    Some((target, drive, name)),
                )),
                Intent::Preview if DiskFormat::for_path(&name) == Some(DiskFormat::D64) => {
                    Ok(Reply::Disk(preview::disk::ProgramDisk::parse(data)?, None))
                }
                Intent::Preview if view::is_picture(&name) => {
                    picture(&name, data).map(Reply::Image)
                }
                Intent::Preview => describe(&name, &data).map(Reply::PreviewText),
                Intent::Save(folder) => Ok(Reply::Save(folder, name, data)),
                Intent::Send(target, action) => Ok(Reply::Send(target, action, name, data)),
            }
        });
    }
    fn poll(&mut self) -> Option<Result<Reply, String>> {
        let reply = match self.pending.as_ref()?.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err("Assembly64 worker stopped".into()),
        };
        self.finish_request();
        Some(reply)
    }
    fn finish_request(&mut self) {
        self.picker = None;
        self.pending = None;
    }
}

impl MonkeyCommanderApp {
    pub(super) fn open_assembly(&mut self) {
        let mut b = self.assembly_browser.take().unwrap_or_default();
        let (here, other) = self.output_dirs();
        b.folder = std::iter::once(here)
            .chain(other)
            .find(|p| !is_remote(p) && !is_device(p) && p.is_dir())
            .unwrap_or_default();
        b.focus = true;
        b.target = 0;
        #[cfg(not(test))]
        b.catalogue.refresh(&self.ctx);
        self.modal = Modal::Assembly64(b);
    }

    fn assembly_reply(
        &mut self,
        ctx: &egui::Context,
        b: &mut Browser,
        reply: Reply,
    ) -> Result<(), String> {
        match reply {
            Reply::Disk(disk, launch) => {
                if let Some((target, drive, name)) = launch {
                    self.launch_d64(ctx, target, drive, name, disk.bytes.clone(), None);
                }
                b.disk = Some(disk);
            }
            Reply::PreviewText(text) => b.preview = text,
            Reply::Image(image) => {
                b.image = Some(ctx.load_texture(
                    "assembly64-preview",
                    image,
                    egui::TextureOptions::NEAREST,
                ));
            }
            Reply::Folder(path, download) => {
                if let Some(folder) = path {
                    b.folder = folder;
                    if let Some((release, file)) = download {
                        b.fetch(ctx, release, file, Intent::Save(b.folder.clone()));
                    }
                }
            }
            Reply::Results(query, offset, results) => {
                if results.is_empty() && offset > 0 {
                    b.status = tr!("Больше нет результатов", "No more results").into();
                    return Ok(());
                }
                b.query = query;
                b.offset = offset;
                b.results = results;
                b.favourites = false;
                b.clear_files();
                if b.results.is_empty() {
                    b.status = tr!("Ничего не найдено", "No matches").into();
                }
            }
            Reply::Entries(files) => {
                b.entries = files;
                if b.entries.is_empty() {
                    b.status = tr!("Нет файлов", "No files in this release").into();
                }
            }
            Reply::Save(folder, path, data) => {
                let dest = folder.join(path);
                monkey_commander_infra::write_new_file(&dest, &data)
                    .map_err(|e| format!("{} — {e}", dest.display()))?;
                self.reload_dirs(&[folder]);
                b.status = trf!("Сохранено в {}", "Saved to {}", dest.display());
            }
            Reply::Send(target, action, path, data) => {
                self.launch_source(
                    ctx,
                    target,
                    action,
                    MediaSource::Memory {
                        path,
                        bytes: data.into(),
                    },
                );
            }
        }
        Ok(())
    }

    pub(super) fn assembly_ui(
        &mut self,
        ctx: &egui::Context,
        b: &mut Browser,
        esc: bool,
        enter: bool,
    ) -> bool {
        if let Some(form) = &mut b.connection {
            if !self.connect_ui(ctx, form, esc, enter) {
                b.connection = None;
                b.target = 0;
                ctx.request_repaint();
            }
            return true;
        }
        if esc && egui::Popup::is_id_open(ctx, view::rights_popup()) {
            egui::Popup::close_id(ctx, view::rights_popup());
        } else if esc {
            b.finish_request();
            return false;
        }
        b.catalogue.poll();
        if let Some(reply) = b.poll() {
            if let Err(e) = reply.and_then(|reply| self.assembly_reply(ctx, b, reply)) {
                b.status = e;
                b.error = true;
            }
            if !matches!(self.modal, Modal::None) {
                return false;
            }
        }
        self.assembly_window(ctx, b, enter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monkey_commander_infra::ultimate::MountMode;

    #[test]
    fn browser_renders_files_and_drops_queued_commands_on_escape() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.restore_session = false;
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Some(std::env::current_dir().unwrap()),
            settings,
        );
        app.open_assembly();
        let Modal::Assembly64(b) = &mut app.modal else {
            panic!("browser did not open")
        };
        b.results.push(Release {
            name: "Sample".into(),
            id: "17".into(),
            ..Default::default()
        });
        b.selected = Some(0);
        b.entries.push(File {
            id: 0,
            path: "sample.prg".into(),
            size: 2,
        });
        let (tx, rx) = mpsc::channel();
        b.pending = Some(rx);
        assert!(
            tx.send(Ok(Reply::PreviewText(
                describe(Path::new("sample.prg"), &[1, 8]).unwrap()
            )))
            .is_ok()
        );
        for _ in 0..2 {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 650.))),
                    ..Default::default()
                },
                |_| app.modal_ui(&ctx),
            )
            .textures_delta
            .clear();
        }
        let Modal::Assembly64(b) = &mut app.modal else {
            panic!("browser closed")
        };
        assert!(b.preview.contains("0801"));
        let before = b.folder.clone();
        let (tx, rx) = mpsc::channel();
        b.pending = Some(rx);
        b.picker = Some(Arc::new(()));
        assert!(
            tx.send(Ok(Reply::Folder(
                None,
                Some((b.results[0].clone(), b.entries[0].clone()))
            )))
            .is_ok()
        );
        ctx.run_ui(Default::default(), |_| app.modal_ui(&ctx))
            .textures_delta
            .clear();
        let Modal::Assembly64(b) = &mut app.modal else {
            panic!("browser closed")
        };
        assert_eq!(b.folder, before);
        assert!(b.pending.is_none() && b.picker.is_none());
        let token = Arc::new(());
        let active = Arc::downgrade(&token);
        b.picker = Some(token);
        let (tx, rx) = mpsc::channel();
        b.pending = Some(rx);
        ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |_| app.modal_ui(&ctx),
        )
        .textures_delta
        .clear();
        assert!(matches!(app.modal, Modal::None));
        assert!(active.upgrade().is_none());
        assert!(tx.send(Ok(Reply::Entries(Vec::new()))).is_err());
        app.open_assembly();
        let Modal::Assembly64(b) = &app.modal else {
            panic!("browser did not reopen")
        };
        assert_eq!(b.entries[0].path, "sample.prg");
        assert!(b.pending.is_none());
    }

    #[test]
    fn disconnected_link_opens_ultimate_and_escape_preserves_the_release() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.restore_session = false;
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Some(std::env::current_dir().unwrap()),
            settings,
        );
        app.open_assembly();
        let Modal::Assembly64(b) = &mut app.modal else { panic!() };
        b.term = "wiz".into();
        b.results.push(Release { name: "Wizball".into(), ..Default::default() });
        b.selected = Some(0);
        b.entries.push(File { id: 0, path: "Wizball.sid".into(), size: 100 });
        b.preview = "SID preview".into();
        let mut time = 0.;
        let mut frame = |app: &mut MonkeyCommanderApp, events| {
            time += 0.2;
            let mut out = ctx.run_ui(egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 800.))),
                events,
                ..Default::default()
            }, |_| app.modal_ui(&ctx));
            out.textures_delta.clear();
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == tr!("Ultimate не подключён", "Ultimate disconnected") =>
                    Some(t.visual_bounding_rect().center()),
                _ => None,
            })
        };
        for _ in 0..4 { frame(&mut app, vec![]); }
        let pos = frame(&mut app, vec![]).unwrap();
        for pressed in [true, false] {
            frame(&mut app, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            }]);
        }
        let Modal::Assembly64(b) = &app.modal else { panic!() };
        assert!(b.connection.is_some());
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Key {
            key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
        }]);
        let Modal::Assembly64(b) = &app.modal else { panic!() };
        assert!(b.connection.is_none());
        assert_eq!(b.selected, Some(0));
        assert_eq!(b.term, "wiz");
        assert_eq!(b.preview, "SID preview");
    }

    #[test]
    fn catalogue_and_detail_fit_the_viewport() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.restore_session = false;
        let mut app = MonkeyCommanderApp::with_settings(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Some(std::env::current_dir().unwrap()),
            settings,
        );
        app.open_assembly();
        app.settings
            .assembly_searches
            .push(("Top games".into(), "category:games rating:>=8".into()));
        let mut time = 0.;
        for size in [vec2(1440., 900.), vec2(900., 650.), vec2(720., 560.)] {
            for mode in 0..3 {
                let Modal::Assembly64(b) = &mut app.modal else {
                    panic!()
                };
                b.clear_files();
                b.results.clear();
                if mode > 0 {
                    b.results.push(Release {
                        name: "Sample release".into(),
                        category: 1,
                        id: "247214".into(),
                        group: Some("Sample group".into()),
                        released: Some("2024-11-02".into()),
                        rating: Some(10.),
                        ..Default::default()
                    });
                    b.query = "category:demos".into();
                } else {
                    b.query.clear();
                }
                if mode == 2 {
                    b.selected = Some(0);
                    for name in ["sample.sid", "file.prg", "disk.d64", "readme.txt"] {
                        b.entries.push(File {
                            id: 0,
                            path: name.into(),
                            size: 1024,
                        });
                    }
                }
                let screen = Rect::from_min_size(pos2(0., 0.), size);
                for frame in 0..4 {
                    time += 0.25;
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            time: Some(time),
                            ..Default::default()
                        },
                        |_| app.modal_ui(&ctx),
                    );
                    out.textures_delta.clear();
                    if frame != 3 {
                        continue;
                    }
                    let mut labels = Vec::new();
                    for s in out.shapes {
                        if let egui::Shape::Text(t) = s.shape {
                            let text = &t.galley.job.text;
                            let rect = t.visual_bounding_rect();
                            labels.push((text.clone(), rect));
                        }
                    }
                    for key in [
                        tr!("Каталог от", "Catalogue by"),
                        "Assembly64",
                        tr!("Источники и права", "Sources & rights"),
                        "Top games",
                        tr!("Папка загрузки…", "Download folder…"),
                        ["HVSC", "Sample release", "sample.sid"][mode],
                    ] {
                        let (_, rect) = labels
                            .iter()
                            .find(|(name, _)| name == key)
                            .unwrap_or_else(|| panic!("{size:?} {mode} {key} missing {labels:?}"));
                        assert!(
                            screen.contains_rect(*rect),
                            "{size:?} {mode} {key} {rect:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn routes_only_supported_media() {
        let action = |path: &str| {
            action_for(
                &File {
                    id: 1,
                    path: path.into(),
                    size: 2,
                },
                true,
            )
        };
        assert_eq!(
            action("dir/game.D64"),
            Some(MediaAction::Mount {
                drive: Drive::B,
                mode: MountMode::ReadOnly
            })
        );
        assert_eq!(action("tune.sid"), Some(MediaAction::PlaySid));
        assert_eq!(action("tune.mod"), Some(MediaAction::PlayMod));
        assert_eq!(action("game.bin"), Some(MediaAction::RunCrt));
        assert_eq!(action("game.crt"), Some(MediaAction::RunCrt));
        assert_eq!(action("game.prg"), Some(MediaAction::RunPrg));
        assert_eq!(action("game.P00"), Some(MediaAction::RunPrg));
        assert!(matches!(action("game.G81"), Some(MediaAction::Mount { .. })));
        for name in ["NUL.prg", "game.exe", "disk.zip"] {
            assert_eq!(action(name), None);
        }
    }

    #[test]
    fn preview_handles_short_files() {
        assert!(describe(Path::new("bad.d64"), &[0]).is_err());
        assert!(
            describe(Path::new("test.prg"), &[1, 8])
                .unwrap()
                .contains("0801")
        );
        assert_eq!(describe(Path::new("readme.txt"), b"test").unwrap(), "test");
    }
}
