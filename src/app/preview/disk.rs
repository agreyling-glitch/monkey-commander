use super::*;
use monkey_commander_infra::d64::{Directory, DiskFormat};
use std::fmt::Write as _;

pub(in crate::app) fn load(
    format: DiskFormat,
    path: &Path,
    cancel: &AtomicBool,
) -> Result<(Content, String), String> {
    let (_, directory, info) = read(format, path, cancel)?;
    Ok((Content::Text(directory_listing(&directory)), info))
}

pub(in crate::app) fn image_bytes(format: DiskFormat, path: &Path, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    // FTP servers can omit or round a byte count. One extra byte rules out an
    // oversized image even if its prefix happens to look like a valid disk image.
    let limit = format.max_bytes() + 1;
    let (bytes, reported) = if is_remote(path) {
        monkey_commander_infra::xfer::read_limited(path, limit)
    } else {
        monkey_commander_infra::archive::read(path, limit, false, cancel)
    }
    .map_err(|e| e.to_string())?;
    if cancel.load(Ordering::Relaxed) {
        return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).to_string());
    }
    if reported > format.max_bytes() as u64 || bytes.len() > format.max_bytes() {
        return Err(trf!(
            "Образ слишком велик для {format}.",
            "Image exceeds the supported {format} size."
        ));
    }
    if reported > bytes.len() as u64 {
        return Err(trf!(
            "Прочитана лишь часть образа {format}.",
            "The {format} image was only partially read."
        ));
    }
    Ok(bytes)
}

fn read(format: DiskFormat, path: &Path, cancel: &AtomicBool) -> Result<(Vec<u8>, Directory, String), String> {
    let bytes = image_bytes(format, path, cancel)?;
    let directory = format.directory(&bytes)?;
    let info = trf!(
        "{format} · {} дорожек · {}",
        "{format} · {} tracks · {}",
        directory.tracks,
        format_size(bytes.len() as u64)
    );
    Ok((bytes, directory, info))
}

/// Retain the exact image used for the directory. Slot numbers only identify
/// files within that snapshot, particularly on disks with duplicate names.
pub(in crate::app) struct ProgramDisk {
    pub(in crate::app) bytes: Arc<[u8]>,
    directory: Directory,
    pub(in crate::app) selected: Option<usize>,
}

impl ProgramDisk {
    pub(in crate::app) fn parse(bytes: Vec<u8>) -> Result<Self, String> {
        let directory = DiskFormat::D64.directory(&bytes)?;
        Ok(Self::new(bytes, directory))
    }

    fn new(bytes: Vec<u8>, directory: Directory) -> Self {
        let selected = directory.entries.iter().find(|e| e.runnable_prg()).map(|e| e.slot);
        Self { bytes: bytes.into(), directory, selected }
    }

    pub(super) fn load(format: DiskFormat, path: &Path, cancel: &AtomicBool) -> Result<(Self, String), String> {
        let (bytes, directory, info) = read(format, path, cancel)?;
        Ok((Self::new(bytes, directory), info))
    }

    pub(in crate::app) fn show(&mut self, ui: &mut Ui, height: f32, connected: bool) -> Option<usize> {
        let mut run = None;
        let disk = &self.directory;
        let start = ui.cursor().top();
        let tip = if !connected {
            tr!("Подключите Ultimate", "Connect an Ultimate first")
        } else {
            tr!("Подключить диск только для чтения и перезапустить C64 с выбранной программой",
                "Mount read-only and reset the C64 to run the selected PRG")
        };
        ui.horizontal(|ui| {
            let button = egui::Button::new(tr!("Подключить и запустить", "Mount & Run"));
            if ui.add_enabled(connected && self.selected.is_some(), button)
                .on_hover_text(tip)
                .on_disabled_hover_text(if connected {
                    tr!("Нет доступных программ", "No readable PRGs")
                } else {
                    tr!("Сначала подключитесь к Ultimate 64.", "Connect to your Ultimate 64 first.")
                })
                .clicked()
            {
                run = self.selected;
            }
            let label = format!("{}  {} {}", disk.title, disk.id, disk.dos_type);
            ui.add(egui::Label::new(RichText::new(&label).font(disk_mono(13.))).truncate()).on_hover_text(label);
        });
        let available = (height - (ui.cursor().top() - start)).max(32.);
        egui::ScrollArea::both().id_salt(("programs", self.bytes.as_ptr() as usize))
            .min_scrolled_height(0.).max_height(available).auto_shrink([false, false]).show(ui, |ui| {
                if self.selected.is_none() {
                    ui.weak(tr!("Нет доступных программ", "No readable PRGs"));
                }
                ui.spacing_mut().item_spacing.y = 1.;
                for entry in &disk.entries {
                    let slot = entry.slot;
                    let splat = if entry.splat { "*" } else { " " };
                    let locked = if entry.locked { "<" } else { "" };
                    let line = format!("{:>4}  {:<16} {splat}{}{locked}", entry.blocks, entry.name, entry.file_type);
                    let text = RichText::new(line).font(disk_mono(13.));
                    if !entry.runnable_prg() {
                        ui.label(text.color(TEXT_SOFT()));
                        continue;
                    }
                    let id = ui.scope_id().with((self.bytes.as_ptr() as usize, slot));
                    let response = ui.selectable_label(self.selected == Some(slot), text).on_hover_text(tip);
                    if response.clicked() || response.secondary_clicked() {
                        self.selected = Some(slot);
                    }
                    if connected && row_double_clicked(&response, id) {
                        run = Some(slot);
                    }
                    response.context_menu(|ui| {
                        menu_style(ui, 210.0);
                        let label = tr!("Запустить на Ultimate", "Run on Ultimate");
                        if menubar::context_item(ui, Glyph::Resume, label, "", connected, false).on_hover_text(tip).clicked() {
                            run = Some(slot);
                            ui.close();
                        }
                    });
                }
                if let Some(free) = disk.free_blocks {
                    ui.label(RichText::new(trf!("Свободно блоков: {free}", "{free} BLOCKS FREE.")).font(disk_mono(13.)));
                }
            });
        run
    }
}

pub(super) fn load_tapecart(path: &Path) -> std::io::Result<(Content, String)> {
    let volume = monkey_commander_infra::tapecart::Volume::open(path)?;
    let count = volume.games.len();
    let info = trf!("TCRT · программ: {count}", "TCRT · programs: {count}");
    let mut listing = String::new();
    if volume.games.is_empty() {
        listing.push_str(tr!("Том пуст", "No programs on this volume"));
    } else {
        let name = tr!("Имя", "Name");
        let bytes = tr!("Байты", "Bytes");
        let load = tr!("Адрес", "Load address");
        let width = volume
            .games
            .iter()
            .map(|g| g.filename().chars().count())
            .max()
            .unwrap_or(0)
            .max(name.chars().count());
        let _ = writeln!(listing, "{name:<width$}  {bytes:>6}  {load}");
        for game in &volume.games {
            let _ = writeln!(
                listing,
                "{:<width$}  {:>6}  ${:04X}",
                game.filename(),
                game.prg_size(),
                game.load_address()
            );
        }
    }
    Ok((Content::Text(listing), info))
}

fn directory_listing(directory: &Directory) -> String {
    let title = if directory.title.is_empty() {
        tr!("Без названия", "Untitled")
    } else {
        &directory.title
    };
    let id = if directory.id.is_empty() {
        "—"
    } else {
        &directory.id
    };
    let dos = if directory.dos_type.is_empty() {
        "—"
    } else {
        &directory.dos_type
    };
    let mut listing = format!("\"{title}\"\nID {id}    DOS {dos}\n\n");
    if directory.entries.is_empty() {
        listing.push_str(tr!("Диск пуст", "No files on this disk"));
        listing.push('\n');
    } else {
        let blocks = tr!("Блоки", "Blocks");
        let name = tr!("Имя", "Name");
        let kind = tr!("Тип", "Type");
        let width = directory
            .entries
            .iter()
            .map(|entry| entry.name.chars().count() + 2)
            .max()
            .unwrap_or(18)
            .max(18);
        let _ = writeln!(listing, "{blocks:>6}  {name:<width$}  {kind}");
        for entry in &directory.entries {
            let name = format!("\"{}\"", entry.name);
            let splat = if entry.splat { "*" } else { " " };
            let locked = if entry.locked { "<" } else { "" };
            let _ = writeln!(
                listing,
                "{:>6}  {name:<width$} {splat}{}{locked}",
                entry.blocks, entry.file_type
            );
        }
    }
    if let Some(free) = directory.free_blocks {
        let _ = write!(
            listing,
            "\n{}",
            trf!("Свободно блоков: {free}", "{free} BLOCKS FREE.")
        );
    }
    listing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_disk_double_click_runs_the_second_entry_only_when_connected() {
        let mut bytes = vec![0; 683 * 256];
        let dir = 358 * 256;
        bytes[dir - 256..dir - 253].copy_from_slice(&[18, 1, 0x41]);
        bytes[dir + 1] = 255;
        for (i, name) in [b"BOOT", b"GAME"].into_iter().enumerate() {
            let s = dir + 32 * i;
            bytes[s + 2] = 0x82;
            bytes[s + 3] = 1;
            bytes[s + 4] = i as u8;
            bytes[s + 5..s + 21].fill(0xa0);
            bytes[s + 5..s + 9].copy_from_slice(name);
            bytes[s + 30] = 1;
            bytes[i * 256 + 1..i * 256 + 5].copy_from_slice(&[4, 1, 8, 0]);
        }
        for connected in [false, true] {
            let mut disk = ProgramDisk::parse(bytes.clone()).unwrap();
            let first = disk.directory.entries[0].slot;
            let second = disk.directory.entries[1].slot;
            assert_eq!(disk.selected, Some(first));
            let ctx = egui::Context::default();
            theme::apply(&ctx, &Default::default());
            let mut pos = egui::Pos2::ZERO;
            let mut runs = Vec::new();
            for frame in 0..5 {
                let mut input = egui::RawInput {
                    time: Some(frame as f64 * 0.04),
                    ..Default::default()
                };
                if frame > 0 {
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary,
                        pressed: frame % 2 == 1, modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut out = ctx.run_ui(input, |ui| {
                    begin_row_clicks(&ctx);
                    runs.extend(disk.show(ui, 350., connected));
                });
                out.textures_delta.clear();
                pos = out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text.contains("GAME") => Some(t.visual_bounding_rect().center()),
                    _ => None,
                }).unwrap();
            }
            assert_eq!(disk.selected, Some(second));
            assert_eq!(runs, if connected { vec![second] } else { vec![] });
        }
    }

    #[test]
    #[ignore = "requires OneLoad64 v5 volume 1"]
    fn f3_oneload_directory() {
        let path = PathBuf::from(std::env::var_os("MONKEY_TCRT_VOL1").unwrap());
        let (doc, _) = load_document(&path, &AtomicBool::new(false), false).unwrap();
        let Document::File(Content::Text(listing)) = doc else {
            panic!("expected Tapecart directory text");
        };
        let row = listing
            .lines()
            .find(|line| line.contains("10th Frame.prg"))
            .unwrap();
        assert!(row.contains("29260") && row.contains("$0801"), "{row}");
    }

    #[test]
    fn disk_font_displays_petscii_graphics_without_system_fonts() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.fonts_mut(|fonts| {
                let font = disk_mono(13.0);
                for ch in "£↑←π♠♥♣♦╳🭲🭽🮌🮏▚".chars() {
                    assert!(fonts.has_glyph(&font, ch), "missing PETSCII glyph {ch}");
                }
            });
        })
        .textures_delta
        .clear();
    }

    // Use VICE-formatted, single-file test disks named viewer.d64/.d71/.d81.
    #[test]
    #[ignore = "requires prepared local test images and an Ultimate FTP connection"]
    fn f3_disk_directories_match_on_physical_ultimate() -> Result<(), Box<dyn std::error::Error>> {
        use monkey_commander_infra::net;
        let local = PathBuf::from(std::env::var("MONKEY_DISK_VIEW_LOCAL")?);
        let remote = PathBuf::from(std::env::var("MONKEY_DISK_VIEW_FTP")?);
        let (site, folder) = monkey_commander_domain::remote::split(&remote).unwrap();
        net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
        let ctx = egui::Context::default();
        theme::apply(&ctx, &Default::default());
        let inspect = |path: PathBuf| {
            let mut viewer = Preview::new(path);
            let end = std::time::Instant::now() + Duration::from_secs(40);
            loop {
                ctx.run_ui(egui::RawInput::default(), |_| {
                    viewer.show(&ctx, false);
                })
                .textures_delta
                .clear();
                if !viewer.loading {
                    break;
                }
                assert!(std::time::Instant::now() < end, "F3 timed out");
                std::thread::sleep(Duration::from_millis(15));
            }
            assert!(viewer.error.is_none(), "{:?}", viewer.error);
            (
                viewer.disk.as_ref().map(|d| directory_listing(&d.directory)).or_else(|| viewer.text.take()).expect("disk directory"),
                viewer.info.clone(),
            )
        };
        for (ext, free) in [("d64", 663), ("d71", 1327), ("d81", 3159)] {
            let name = format!("viewer.{ext}");
            let expected = inspect(local.join(&name));
            let actual = inspect(site.path(&format!("{folder}/{name}")));
            assert_eq!(actual, expected);
            for field in [
                "ART TEST",
                "MC",
                "ART ♠♥🮌🮏£↑🭲[0D]",
                "PRG",
                &free.to_string(),
            ] {
                assert!(actual.0.contains(field), "Missing {field}: {}", actual.0);
            }
            println!("{}\n{}", actual.1, actual.0);
        }
        net::disconnect(&site);
        Ok(())
    }
}
