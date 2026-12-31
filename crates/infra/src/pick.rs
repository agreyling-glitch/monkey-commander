//! Native file and folder pickers.

use monkey_commander_domain::tr;
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::file_dialog_in;
#[cfg(target_os = "linux")]
pub use linux::key_file;
#[cfg(target_os = "linux")]
pub(crate) use linux::icon_file;

/// Pick a private key file, starting in `start` (or `~/.ssh`). `owner` — the
/// window the dialog belongs to (0 for none).
#[cfg(windows)]
pub fn key_file(owner: isize, start: Option<&Path>) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter: Vec<u16> = tr!(
        "Все файлы\0*.*\0Ключи OpenSSH (id_*)\0id_*\0Ключи PEM\0*.pem;*.key\0\0",
        "All files\0*.*\0OpenSSH keys (id_*)\0id_*\0PEM keys\0*.pem;*.key\0\0"
    )
    .encode_utf16()
    .collect();
    let title: Vec<u16> = tr!("Выберите файл закрытого ключа\0", "Choose the private key file\0").encode_utf16().collect();
    let ssh = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".ssh"));
    let dir = start
        .and_then(|p| if p.is_dir() { Some(p.to_path_buf()) } else { p.parent().map(Path::to_path_buf) })
        .filter(|d| d.is_dir())
        .or(ssh.filter(|d| d.is_dir()));
    let dir_w: Option<Vec<u16>> = dir.map(|d| d.to_string_lossy().encode_utf16().chain(Some(0)).collect());
    let mut buf = vec![0u16; 4096];
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner as _;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    if let Some(d) = &dir_w {
        ofn.lpstrInitialDir = d.as_ptr();
    }
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_HIDEREADONLY;
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn key_file(_owner: isize, _start: Option<&Path>) -> Option<PathBuf> {
    None
}

/// Explorer folder picker for a dedicated worker thread. Resolving the initial
/// folder and loading shell extensions can both take time.
#[cfg(windows)]
pub fn explorer_folder(
    owner: isize, start: &Path, title: &str, still_open: impl FnOnce() -> bool,
) -> Result<Option<PathBuf>, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::{HRESULT, HSTRING};
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
        IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };

    fn choose(
        owner: isize, start: &Path, title: &str, still_open: impl FnOnce() -> bool,
    ) -> windows::core::Result<Option<PathBuf>> {
        unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            if !start.as_os_str().is_empty() {
                let item: windows::core::Result<IShellItem> =
                    SHCreateItemFromParsingName(&HSTRING::from(start), None);
                if let Ok(item) = item {
                    // The folder may have disappeared since the browser opened.
                    let _ = dialog.SetFolder(&item);
                }
            }
            // The user can cancel while the shell resolves the initial folder.
            if !still_open() { return Ok(None); }
            if let Err(e) = dialog.Show((owner != 0).then_some(HWND(owner as _))) {
                if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                    return Ok(None);
                }
                return Err(e);
            }
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = OsString::from_wide(name.as_wide());
            CoTaskMemFree(Some(name.0.cast()));
            Ok(Some(path.into()))
        }
    }

    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|e| e.to_string())?;
        let result = choose(owner, start, title, still_open);
        CoUninitialize();
        result.map_err(|e| e.to_string())
    }
}

/// Run Zenity on the picker worker so the GTK dialog can use Wayland or X11
/// without taking over the application's event loop.
#[cfg(target_os = "linux")]
pub fn explorer_folder(
    _owner: isize, start: &Path, title: &str, still_open: impl FnOnce() -> bool,
) -> Result<Option<PathBuf>, String> {
    let mut dialog = std::process::Command::new("zenity");
    dialog.args(["--file-selection", "--directory", "--title", title]);
    if start.is_absolute() && start.is_dir() {
        // A trailing slash opens the directory instead of selecting it in its parent.
        dialog.arg("--filename").arg(start.join(""));
    }
    if !still_open() { return Ok(None); }
    let output = linux::run(&mut dialog)?;
    linux_folder_selection(output.status.code(), &output.stdout)
}

#[cfg(target_os = "linux")]
fn linux_folder_selection(code: Option<i32>, stdout: &[u8]) -> Result<Option<PathBuf>, String> {
    let folder = linux::selection(code, stdout)?;
    if folder.as_ref().is_some_and(|p| !p.is_dir()) {
        return Err(tr!("Выбранная папка недоступна", "Selected folder is unavailable").into());
    }
    Ok(folder)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_folder_picker_preserves_names_and_distinguishes_cancel_from_failure() {
    use std::os::unix::ffi::OsStrExt;
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("Café & C64 ");
    std::fs::create_dir(&folder).unwrap();
    let mut output = folder.as_os_str().as_bytes().to_vec();
    output.push(b'\n');
    assert_eq!(linux_folder_selection(Some(0), &output).unwrap(), Some(folder));
    assert_eq!(linux_folder_selection(Some(1), &output).unwrap(), None);
    assert!(linux_folder_selection(Some(0), b"\n").is_err());
    assert!(linux_folder_selection(Some(0), b".\n").is_err());
    assert!(linux_folder_selection(Some(255), b"").is_err());
    assert!(linux_folder_selection(None, b"").is_err());
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn explorer_folder(
    owner: isize, start: &Path, title: &str, still_open: impl FnOnce() -> bool,
) -> Result<Option<PathBuf>, String> {
    let _ = (owner, start, title, still_open);
    Ok(None)
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn explorer_folder_can_cancel_before_showing() {
    let start = std::env::current_dir().unwrap();
    let mut resolved = false;
    let path = explorer_folder(0, &start, "Assembly64", || {
        resolved = true;
        false
    }).unwrap();
    assert!(resolved && path.is_none());
}

/// Choose a Monkey Commander settings file to import.
pub fn settings_open(owner: isize) -> Option<PathBuf> {
    file_dialog(owner, Dialog::Import)
}

/// Choose where to export the settings; `.txt` is added when no extension is typed.
pub fn settings_save(owner: isize) -> Option<PathBuf> {
    file_dialog(owner, Dialog::Export)
}

pub fn ultimate_json(owner: isize, save: bool) -> Option<PathBuf> {
    file_dialog(owner, if save { Dialog::SaveJson } else { Dialog::OpenJson })
}

pub fn palette_open(owner: isize) -> Option<PathBuf> {
    file_dialog(owner, Dialog::Palette)
}

#[derive(Clone, Copy, PartialEq)]
enum Dialog { ImportMonkey, ExportMonkey, OpenPrg, OpenNative, SaveMcReu, SaveMcGeo, OpenGeoRam, OpenExpansion, OpenReu, SaveReu, SaveGeoRam, OpenDisk, SaveDisk, ActionReplay, SavePrg, Import, Export, ImportFreeze, ExportFreeze, Palette, SaveJson, OpenJson, Cover, Game, Library, Sid, Vice }

pub fn expansion_open(mode: crate::ultimate::reu::Mode, folder: Option<&Path>) -> Result<Option<PathBuf>, String> {
    use crate::ultimate::reu::Mode;
    let dialog = match mode {
        Mode::Reu => Dialog::OpenReu,
        Mode::GeoRam => Dialog::OpenGeoRam,
        Mode::Disabled => Dialog::OpenExpansion,
    };
    #[cfg(target_os = "linux")]
    return Ok(linux::expansion_dialog(dialog, folder)?.map(|(path, _)| path));
    #[cfg(not(target_os = "linux"))]
    Ok(file_dialog_in(0, dialog, folder))
}

pub fn expansion_save(format: crate::ultimate::reu::BackupFormat) -> Result<Option<(PathBuf, bool)>, String> {
    use crate::ultimate::reu::BackupFormat;
    let dialog = match format {
        BackupFormat::Reu => Dialog::SaveReu,
        BackupFormat::GeoRam => Dialog::SaveGeoRam,
    };
    #[cfg(target_os = "linux")]
    return linux::expansion_dialog(dialog, None);
    #[cfg(not(target_os = "linux"))]
    Ok(file_dialog(0, dialog).map(|path| {
        let replace = path.exists();
        (path, replace)
    }))
}

pub fn native_save(memory: Option<crate::ultimate::CheckpointMemory>) -> Option<PathBuf> {
    use crate::ultimate::CheckpointMemory;
    file_dialog(0, match memory {
        None => Dialog::OpenNative,
        Some(CheckpointMemory::Reu(_)) => Dialog::SaveMcReu,
        Some(CheckpointMemory::GeoRam(_)) => Dialog::SaveMcGeo,
    })
}

pub fn monkey_file(save: bool) -> Option<PathBuf> {
    file_dialog(0, if save { Dialog::ExportMonkey } else { Dialog::ImportMonkey })
}

pub fn checkpoint_file(save: bool) -> Option<PathBuf> {
    file_dialog(0, if save { Dialog::ExportFreeze } else { Dialog::ImportFreeze })
}

pub fn action_replay_cart() -> Option<PathBuf> {
    file_dialog(0, Dialog::ActionReplay)
}

pub fn checkpoint_disk(save: bool) -> Option<PathBuf> {
    file_dialog(0, if save { Dialog::SaveDisk } else { Dialog::OpenDisk })
}

pub fn freezer_program() -> Option<PathBuf> {
    file_dialog(0, Dialog::OpenPrg)
}

pub fn checkpoint_prg_save() -> Option<PathBuf> {
    file_dialog(0, Dialog::SavePrg)
}

pub fn sid_file() -> Option<PathBuf> {
    file_dialog(0, Dialog::Sid)
}

pub fn game_file(folder: Option<&Path>) -> Option<PathBuf> {
    file_dialog_in(0, Dialog::Game, folder)
}

pub fn game_cover() -> Option<PathBuf> {
    file_dialog(0, Dialog::Cover)
}

pub fn vice_application(folder: Option<&Path>) -> Option<PathBuf> {
    file_dialog_in(0, Dialog::Vice, folder)
}

pub fn portable_library(folder: &Path) -> Option<PathBuf> {
    file_dialog_in(0, Dialog::Library, Some(folder))
}

fn file_dialog(owner: isize, dialog: Dialog) -> Option<PathBuf> {
    file_dialog_in(owner, dialog, None)
}

#[cfg(windows)]
fn file_dialog_in(owner: isize, dialog: Dialog, folder: Option<&Path>) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let geo = matches!(dialog, Dialog::SaveGeoRam | Dialog::OpenGeoRam);
    let expansion = dialog == Dialog::OpenExpansion;
    let reu = matches!(dialog, Dialog::SaveReu | Dialog::OpenReu);
    let disk = matches!(dialog, Dialog::OpenDisk | Dialog::SaveDisk);
    let native_save = match dialog {
        Dialog::Sid => Some(("SID music (*.sid)\0*.sid\0\0", "Choose SID music\0", "sid\0", "")),
        Dialog::Vice => Some(("VICE C64 (x64sc.exe, x64.exe)\0x64sc.exe;x64.exe\0\0", "Choose VICE\0", "exe\0", "")),
        Dialog::Library => Some(("Portable game library (*.zip)\0*.zip\0\0", "Review portable library\0", "zip\0", "")),
        Dialog::Game => Some(("C64 games and music\0*.prg;*.p00;*.crt;*.bin;*.sid;*.mod;*.d64;*.d71;*.d81;*.g64;*.g71;*.g81\0\0", "Locate replacement file\0", "\0", "")),
        Dialog::ImportMonkey => Some(("Monkey Freeze (*.mfreeze)\0*.mfreeze\0\0", "Import trusted Monkey Freeze save\0", "mfreeze\0", "")),
        Dialog::ExportMonkey => Some(("Monkey Freeze (*.mfreeze)\0*.mfreeze\0\0", "Export Monkey Freeze save\0", "mfreeze\0", "Game.mfreeze")),
        Dialog::OpenNative => Some(("Game checkpoints\0*.crt;*.mcreu;*.mcgeo\0\0", "Import trusted game checkpoint\0", "\0", "")),
        Dialog::SaveMcGeo => Some(("GeoRAM checkpoint\0*.mcgeo\0\0", "Export game checkpoint\0", "mcgeo\0", "Game-save.mcgeo")),
        Dialog::SaveMcReu => Some(("REU checkpoint\0*.mcreu\0\0", "Export game checkpoint\0", "mcreu\0", "Game-save.mcreu")),
        _ => None,
    };
    let save = matches!(dialog, Dialog::ExportMonkey | Dialog::SaveMcReu | Dialog::SaveMcGeo) || dialog == Dialog::SaveGeoRam || matches!(dialog, Dialog::SaveReu | Dialog::SaveDisk | Dialog::SavePrg | Dialog::Export | Dialog::ExportFreeze | Dialog::SaveJson);
    let json = matches!(dialog, Dialog::OpenJson | Dialog::SaveJson);
    let crt = matches!(dialog, Dialog::ActionReplay | Dialog::ImportFreeze | Dialog::ExportFreeze);
    let filter: Vec<u16> = if dialog == Dialog::OpenPrg { "Commodore 64 program (*.prg)\0*.prg\0\0" } else if let Some(f) = native_save { f.0 } else if expansion { "Expansion images (*.reu, *.georam)\0*.reu;*.georam\0\0" } else if geo { "GeoRAM image (*.georam)\0*.georam\0\0" } else if reu { "REU image (*.reu)\0*.reu\0\0" } else if disk { "Action Replay checkpoint (*.d64)\0*.d64\0\0" } else if dialog == Dialog::SavePrg { "Action Replay backup (*.prg)\0*.prg\0\0" } else if dialog == Dialog::Cover { "Cover images\0*.png;*.jpg;*.jpeg;*.webp\0\0" } else if json { "Ultimate configuration (*.json)\0*.json\0\0" } else if dialog == Dialog::Palette { "VICE (*.vpl)\0*.vpl\0\0" } else if crt { "C64 cartridge (*.crt)\0*.crt\0\0" } else { tr!(
        "Настройки Monkey Commander (*.txt)\0*.txt\0Все файлы\0*.*\0\0",
        "Monkey Commander settings (*.txt)\0*.txt\0All files\0*.*\0\0"
    ) }
    .encode_utf16()
    .collect();
    let title = if dialog == Dialog::OpenPrg { "Choose a single-load PRG\0" } else if let Some(f) = native_save { f.1 } else if expansion { "Load expansion image\0" } else if dialog == Dialog::OpenGeoRam { "Load GeoRAM image\0" } else if geo { "Save GeoRAM image\0" } else if dialog == Dialog::OpenReu { "Load REU image\0" } else if dialog == Dialog::SaveReu { "Save REU memory\0" } else if disk { "Two-part Action Replay checkpoint\0" } else if dialog == Dialog::SavePrg { "Export Action Replay backup\0" } else if dialog == Dialog::ActionReplay { "Choose Action Replay Professional v5 CRT\0" } else if dialog == Dialog::Cover { "Choose game cover\0" } else if json { "Ultimate configuration\0" } else if dialog == Dialog::Palette {
        tr!("Загрузить палитру VICE\0", "Load VICE palette\0")
    } else if dialog == Dialog::ImportFreeze {
        "Import game save state\0"
    } else if dialog == Dialog::ExportFreeze {
        "Export game save state\0"
    } else if save {
        tr!("Экспорт настроек Monkey Commander\0", "Export Monkey Commander settings\0")
    } else {
        tr!("Импорт настроек Monkey Commander\0", "Import Monkey Commander settings\0")
    };
    let title: Vec<u16> = title.encode_utf16().collect();
    let def_ext: Vec<u16> = if dialog == Dialog::OpenPrg { "prg\0" } else if let Some(f) = native_save { f.2 } else if expansion { "\0" } else if geo { "georam\0" } else if reu { "reu\0" } else if disk { "d64\0" } else if dialog == Dialog::SavePrg { "prg\0" } else if json { "json\0" } else if dialog == Dialog::Palette { "vpl\0" } else if crt { "crt\0" } else { "txt\0" }.encode_utf16().collect();
    let mut buf = vec![0u16; 32_768];
    if save {
        let name = if let Some(f) = native_save { f.3 } else if geo { "Memory.georam" } else if dialog == Dialog::SaveReu { "Memory.reu" } else if disk { "Game-save.d64" } else if dialog == Dialog::SavePrg { "Game-save.prg" } else if json { "ultimate-configuration.json" } else if crt { "Game-freeze.crt" } else { "monkey-commander-settings.txt" };
        for (i, c) in name.encode_utf16().enumerate() {
            buf[i] = c;
        }
    }
    let docs = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents")).filter(|d| d.is_dir());
    let dir_w: Option<Vec<u16>> = folder.or(docs.as_deref()).map(|d| d.as_os_str().encode_wide().chain(Some(0)).collect());
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner as _;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    if let Some(d) = &dir_w {
        ofn.lpstrInitialDir = d.as_ptr();
    }
    let ok = unsafe {
        if save {
            ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_HIDEREADONLY;
            GetSaveFileNameW(&mut ofn)
        } else {
            ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_HIDEREADONLY;
            GetOpenFileNameW(&mut ofn)
        }
    };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    Some(PathBuf::from(OsString::from_wide(&buf[..len])))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn file_dialog_in(_owner: isize, _dialog: Dialog, _folder: Option<&Path>) -> Option<PathBuf> {
    None
}
