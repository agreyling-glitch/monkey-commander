//! Linux file pickers via the desktop portal and Zenity.
mod portal;

use super::{Dialog, Path, PathBuf, tr};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Output};

pub(super) fn run(command: &mut Command) -> Result<Output, String> {
    command.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            tr!(
                "Установите Zenity для выбора файлов и папок",
                "Install Zenity to choose files and folders"
            )
            .to_owned()
        } else {
            format!("Zenity: {e}")
        }
    })
}

pub(super) fn selection(code: Option<i32>, stdout: &[u8]) -> Result<Option<PathBuf>, String> {
    match code {
        Some(1) => Ok(None), // Cancel or close
        Some(0) => {
            // Spaces and even newlines can be part of a Linux filename.
            let path = Path::new(OsStr::from_bytes(stdout.strip_suffix(b"\n").unwrap_or(stdout)));
            if !path.is_absolute() || path.as_os_str().as_bytes().contains(&0) {
                return Err(tr!("Недопустимый путь", "Invalid selection").into());
            }
            Ok(Some(path.to_owned()))
        }
        _ => Err(tr!("Диалог выбора недоступен", "File chooser unavailable").into()),
    }
}

struct FileDialog {
    title: &'static str,
    filters: Vec<&'static str>,
    save_name: Option<&'static str>,
}

fn open(title: &'static str, filter: &'static str) -> FileDialog {
    FileDialog {
        title,
        filters: vec![filter, all_files()],
        save_name: None,
    }
}

fn save(title: &'static str, filter: &'static str, name: &'static str) -> FileDialog {
    FileDialog {
        save_name: Some(name),
        ..open(title, filter)
    }
}

fn spec(dialog: Dialog) -> FileDialog {
    use Dialog::*;
    let settings = tr!(
        "Настройки Monkey Commander | *.txt",
        "Monkey Commander settings | *.txt"
    );
    let cartridge = "C64 cartridge | *.crt";
    let disk = "Action Replay checkpoint | *.d64";
    let json = "Ultimate configuration | *.json";
    let freeze = "Monkey Freeze | *.mfreeze";
    let reu = "REU image | *.reu";
    let geo = "GeoRAM image | *.georam";
    match dialog {
        Import => open(
            tr!("Импорт настроек Monkey Commander", "Import Monkey Commander settings"),
            settings,
        ),
        Export => save(
            tr!("Экспорт настроек Monkey Commander", "Export Monkey Commander settings"),
            settings,
            "monkey-commander-settings.txt",
        ),
        OpenJson => open("Ultimate configuration", json),
        SaveJson => save("Ultimate configuration", json, "ultimate-configuration.json"),
        Palette => open(tr!("Загрузить палитру VICE", "Load VICE palette"), "VICE | *.vpl"),
        ImportMonkey => open("Import trusted Monkey Freeze save", freeze),
        ExportMonkey => save("Export Monkey Freeze save", freeze, "Game.mfreeze"),
        ImportFreeze => open("Import game save state", cartridge),
        ExportFreeze => save("Export game save state", cartridge, "Game-freeze.crt"),
        OpenNative => open(
            "Import trusted game checkpoint",
            "Game checkpoints | *.crt *.mcreu *.mcgeo",
        ),
        SaveMcReu => save("Export game checkpoint", "REU checkpoint | *.mcreu", "Game-save.mcreu"),
        SaveMcGeo => save(
            "Export game checkpoint",
            "GeoRAM checkpoint | *.mcgeo",
            "Game-save.mcgeo",
        ),
        OpenPrg => open("Choose a single-load PRG", "Commodore 64 program | *.prg"),
        SavePrg => save(
            "Export Action Replay backup",
            "Action Replay backup | *.prg",
            "Game-save.prg",
        ),
        OpenDisk => open("Two-part Action Replay checkpoint", disk),
        SaveDisk => save("Two-part Action Replay checkpoint", disk, "Game-save.d64"),
        ActionReplay => open("Choose Action Replay Professional v5 CRT", cartridge),
        OpenExpansion => open("Load expansion image", "Expansion images | *.reu *.georam"),
        OpenReu => open("Load REU image", reu),
        SaveReu => save("Save REU memory", reu, "Memory.reu"),
        OpenGeoRam => open("Load GeoRAM image", geo),
        SaveGeoRam => save("Save GeoRAM image", geo, "Memory.georam"),
        Sid => open("Choose SID music", "SID music | *.sid"),
        Cover => open("Choose game cover", "Cover images | *.png *.jpg *.jpeg *.webp"),
        Game => open(
            "Locate replacement file",
            "C64 games and music | *.prg *.p00 *.crt *.bin *.sid *.mod *.d64 *.d71 *.d81 *.g64 *.g71 *.g81",
        ),
        Library => open("Review portable library", "Portable game library | *.zip"),
        Vice => open("Choose VICE", "VICE C64 | x64sc x64"),
    }
}

fn home_folder(name: &str) -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(name))
        .filter(|d| d.is_dir())
}

fn all_files() -> &'static str {
    tr!("Все файлы | *", "All files | *")
}

impl FileDialog {
    fn filter_parts(filter: &str) -> (&str, Vec<String>) {
        // Linux file globs are case sensitive. C64 collections often use uppercase extensions.
        let (label, globs) = filter.split_once('|').unwrap_or((filter, "*"));
        let mut patterns: Vec<_> = globs.split_whitespace().map(str::to_owned).collect();
        for glob in globs.split_whitespace().filter(|s| s.starts_with("*.")) {
            patterns.push(glob.to_ascii_uppercase());
        }
        (label.trim(), patterns)
    }

    fn command(&self, folder: Option<&Path>) -> Command {
        let mut cmd = Command::new("zenity");
        cmd.args(["--file-selection", "--title", self.title]);
        if self.save_name.is_some() {
            // GTK 4 confirms replacements by default. Older Zenity needs the flag.
            cmd.args(["--save", "--confirm-overwrite"]);
        }
        if let Some(dir) = folder.filter(|p| p.is_absolute() && p.is_dir()) {
            cmd.arg("--filename").arg(dir.join(self.save_name.unwrap_or("")));
        } else if let Some(name) = self.save_name {
            cmd.arg("--filename").arg(name);
        }
        for &filter in &self.filters {
            let (label, patterns) = Self::filter_parts(filter);
            let value = format!("{label} | {}", patterns.join(" "));
            cmd.arg("--file-filter").arg(value);
        }
        cmd
    }

    // Carry the overwrite decision with the final name. A later existence check
    // must never turn a new-file selection into permission to replace a file.
    fn resolve(
        &self,
        mut path: PathBuf,
        confirm: impl FnOnce(&Path) -> bool,
    ) -> Result<Option<(PathBuf, bool)>, String> {
        let invalid = tr!("Выберите обычный файл", "Choose a regular file");
        let Some(name) = self.save_name else {
            return if path.is_file() {
                Ok(Some((path, false)))
            } else {
                Err(invalid.into())
            };
        };
        if !path.parent().is_some_and(Path::is_dir) || path.is_dir() {
            return Err(invalid.into());
        }
        let append = path.extension().is_none_or(OsStr::is_empty);
        if append {
            path.set_extension(Path::new(name).extension().unwrap());
        }
        let replace = match path.symlink_metadata() {
            Ok(meta) if !meta.is_file() => return Err(invalid.into()),
            Ok(_) if !confirm(&path) => return Ok(None),
            Ok(_) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.to_string()),
        };
        Ok(Some((path, replace)))
    }

    fn select(&self, folder: Option<&Path>) -> Result<Option<PathBuf>, String> {
        // Zenity 4 selects an existing file, leaving Name empty for new files.
        // Fall back only if the desktop cannot start the request, never on Cancel.
        if let Some(name) = self.save_name
            && let Ok(request) = portal::Request::save(self, name, folder)
        {
            return request.wait().map_err(|e| e.to_string());
        }
        let out = run(&mut self.command(folder))?;
        selection(out.status.code(), &out.stdout)
    }

    fn choose(&self, folder: Option<&Path>) -> Option<PathBuf> {
        self.select(folder)
            .and_then(|choice| match choice {
                // GTK asked about the original name only. Confirm any appended extension.
                Some(path) => self.resolve(path.clone(), |p| p == path || confirm_replace(p)),
                None => Ok(None),
            })
            .unwrap_or_else(|error| {
                // The public picker API uses None for cancellation. Surface other errors.
                eprintln!("{error}");
                let _ = Command::new("notify-send").args(["Monkey Commander", &error]).status();
                None
            })
            .map(|(path, _)| path)
    }
}

pub(super) fn expansion_dialog(
    dialog: Dialog,
    folder: Option<&Path>,
) -> Result<Option<(PathBuf, bool)>, String> {
    let start = if let Some(backups) = folder {
        if !backups.is_absolute() || !backups.is_dir() {
            return Err(format!(
                "Cannot open {}. Monkey Commander creates this folder when it first backs up expansion memory.",
                backups.display()
            ));
        }
        Some(backups.to_path_buf())
    } else {
        home_folder("Documents")
    };
    let picker = spec(dialog);
    let Some(path) = picker.select(start.as_deref())? else {
        return Ok(None);
    };
    // GTK returns only a path. Another client may have created that file
    // since the dialog closed. Require consent for the exact final image.
    picker.resolve(path, confirm_replace)
}

fn confirm_replace(path: &Path) -> bool {
    let message = tr!("Заменить существующий файл?", "Replace the existing file?");
    Command::new("zenity")
        .args(["--question", "--default-cancel", "--no-markup", "--text"])
        .arg(format!("{message}\n{}", path.display()))
        .status()
        .is_ok_and(|s| s.success())
}

pub(super) fn file_dialog_in(_owner: isize, dialog: Dialog, folder: Option<&Path>) -> Option<PathBuf> {
    let start = folder
        .filter(|p| p.is_absolute() && p.is_dir())
        .map(Path::to_owned)
        .or_else(|| home_folder("Documents"));
    spec(dialog).choose(start.as_deref())
}

fn key_folder(start: Option<&Path>) -> Option<PathBuf> {
    start
        .and_then(|p| if p.is_dir() { Some(p) } else { p.parent() })
        .filter(|d| d.is_absolute() && d.is_dir())
        .map(Path::to_owned)
        .or_else(|| home_folder(".ssh"))
}

pub fn key_file(_owner: isize, start: Option<&Path>) -> Option<PathBuf> {
    FileDialog {
        title: tr!("Выберите файл закрытого ключа", "Choose the private key file"),
        filters: vec![all_files(), "OpenSSH | id_*", "PEM | *.pem *.key"],
        save_name: None,
    }
    .choose(key_folder(start).as_deref())
}

pub(crate) fn icon_file() -> Option<PathBuf> {
    open(
        tr!("Выберите значок", "Choose an icon"),
        tr!(
            "Значки и изображения | *.ico *.png *.jpg *.jpeg *.svg *.bmp *.gif *.webp",
            "Icons and images | *.ico *.png *.jpg *.jpeg *.svg *.bmp *.gif *.webp"
        ),
    )
    .choose(home_folder("Pictures").as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn expansion_backup_picker_does_not_fall_back_to_documents() {
        let root = tempfile::tempdir().unwrap();
        let backups = root.path().join("REU backups");
        let error = expansion_dialog(Dialog::OpenExpansion, Some(&backups)).unwrap_err();
        assert!(error.contains("REU backups"));
        assert!(!backups.exists());
        fs::create_dir(&backups).unwrap();
        for dialog in [Dialog::OpenReu, Dialog::OpenGeoRam, Dialog::OpenExpansion] {
            let cmd = spec(dialog).command(Some(&backups));
            assert!(cmd.get_args().any(|arg| arg == backups.join("").as_os_str()));
        }
    }

    #[test]
    fn expansion_save_checks_existing_names_even_with_an_explicit_extension() {
        let root = tempfile::tempdir().unwrap();
        for dialog in [Dialog::SaveReu, Dialog::SaveGeoRam] {
            let picker = spec(dialog);
            let path = root.path().join(picker.save_name.unwrap());
            let new = picker.resolve(path.clone(), |_| panic!()).unwrap();
            fs::write(&path, b"existing").unwrap();
            assert_eq!(new, Some((path.clone(), false)));
            assert_eq!(picker.resolve(path.clone(), |_| false).unwrap(), None);
            assert_eq!(picker.resolve(path.clone(), |_| true).unwrap(), Some((path.clone(), true)));
            assert_eq!(fs::read(path).unwrap(), b"existing");
        }
    }

    #[test]
    fn open_dialogs_filter_files_and_preserve_linux_paths() {
        use Dialog::*;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Café & C64 'files'");
        fs::create_dir(&dir).unwrap();
        for (dialog, pattern) in [
            (Import, "*.txt"),
            (OpenJson, "*.json"),
            (Palette, "*.vpl"),
            (ImportMonkey, "*.mfreeze"),
            (ImportFreeze, "*.crt"),
            (OpenNative, "*.mcgeo"),
            (OpenPrg, "*.prg"),
            (OpenDisk, "*.d64"),
            (ActionReplay, "*.crt"),
            (OpenExpansion, "*.georam"),
            (OpenReu, "*.reu"),
            (OpenGeoRam, "*.georam"),
            (Sid, "*.sid"),
            (Game, "*.d81"),
            (Cover, "*.png"),
            (Library, "*.zip"),
            (Vice, "x64sc"),
        ] {
            let spec = spec(dialog);
            let cmd = spec.command(Some(&dir));
            let args = cmd.get_args().collect::<Vec<_>>();
            assert!(!args.contains(&OsStr::new("--save")));
            assert!(args.contains(&dir.join("").as_os_str()));
            let filter = args[args.iter().position(|arg| *arg == "--file-filter").unwrap() + 1]
                .to_str()
                .unwrap();
            assert!(filter.split_whitespace().any(|s| s == pattern));
            if pattern.starts_with("*.") {
                assert!(filter.contains(&pattern.to_ascii_uppercase()));
            }
            assert!(spec.resolve(dir.clone(), |_| panic!()).is_err());
            let file = dir.join(pattern.replace('*', "Test"));
            fs::write(&file, b"test").unwrap();
            assert_eq!(spec.resolve(file.clone(), |_| panic!()).unwrap(), Some((file, false)));
        }
    }

    #[test]
    fn save_dialogs_supply_defaults_and_confirm_the_final_path() {
        use Dialog::*;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        for (mode, ext) in [
            (Export, "txt"),
            (SaveJson, "json"),
            (ExportMonkey, "mfreeze"),
            (ExportFreeze, "crt"),
            (SaveMcReu, "mcreu"),
            (SaveMcGeo, "mcgeo"),
            (SavePrg, "prg"),
            (SaveDisk, "d64"),
            (SaveReu, "reu"),
            (SaveGeoRam, "georam"),
        ] {
            let spec = spec(mode);
            let cmd = spec.command(Some(dir));
            let args = cmd.get_args().collect::<Vec<_>>();
            assert!(args.contains(&OsStr::new("--save")));
            assert!(args.contains(&OsStr::new("--confirm-overwrite")));
            assert!(args.contains(&dir.join(spec.save_name.unwrap()).as_os_str()));
            let input = dir.join("My game");
            let expected = input.with_extension(ext);
            assert_eq!(
                spec.resolve(input.clone(), |_| panic!()).unwrap(),
                Some((expected.clone(), false))
            );
            fs::write(&expected, b"keep").unwrap();
            assert_eq!(
                spec.resolve(input.clone(), |p| {
                    assert_eq!(p, expected);
                    false
                })
                .unwrap(),
                None
            );
            assert_eq!(spec.resolve(input, |_| true).unwrap(), Some((expected.clone(), true)));
            assert_eq!(fs::read(expected).unwrap(), b"keep");
            let custom = dir.join("explicit.name");
            assert_eq!(spec.resolve(custom.clone(), |_| panic!()).unwrap(), Some((custom, false)));
        }
    }

    #[test]
    fn key_file_starts_with_current_directory_or_key_parent() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        assert_eq!(key_folder(Some(dir)).as_deref(), Some(dir));
        assert_eq!(key_folder(Some(&dir.join("id_example"))).as_deref(), Some(dir));
    }

    #[test]
    fn rejects_unavailable_files_and_save_links() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("file.txt");
        assert!(spec(Dialog::Import).resolve(path.clone(), |_| panic!()).is_err());
        std::os::unix::fs::symlink(root.path().join("other"), &path).unwrap();
        assert!(spec(Dialog::Export).resolve(path, |_| panic!()).is_err());
        assert!(selection(Some(0), b"file\0name").is_err());
        assert!(selection(Some(0), b"/tmp/name\0suffix").is_err());
        assert_eq!(selection(Some(1), b"").unwrap(), None);
    }
}
