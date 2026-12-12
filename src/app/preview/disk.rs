use super::*;
use monkey_commander_infra::d64::{Directory, DiskFormat};
use std::fmt::Write as _;

pub(in crate::app) fn load(
    format: DiskFormat,
    path: &Path,
    cancel: &AtomicBool,
) -> Result<(Content, String), String> {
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
    let directory = format.directory(&bytes)?;
    let info = trf!(
        "{format} · {} дорожек · {}",
        "{format} · {} tracks · {}",
        directory.tracks,
        format_size(bytes.len() as u64)
    );
    Ok((Content::Text(directory_listing(&directory)), info))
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
                viewer.text.take().expect("disk directory"),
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
