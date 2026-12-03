//! Native Windows file and folder pickers.

use monkey_commander_domain::tr;
use std::path::{Path, PathBuf};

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

#[cfg(not(windows))]
pub fn key_file(_owner: isize, _start: Option<&Path>) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub fn folder(owner: isize, start: &Path) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::SendMessageW};

    unsafe extern "system" fn set_start(hwnd: HWND, message: u32, _param: isize, start: isize) -> i32 {
        if message == BFFM_INITIALIZED && start != 0 {
            unsafe { SendMessageW(hwnd, BFFM_SETSELECTIONW, 1, start) };
        }
        0
    }

    let title: Vec<u16> = tr!("Выберите папку для поиска", "Choose a folder to scan").encode_utf16().chain(Some(0)).collect();
    let start: Vec<u16> = start.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut display_name = [0u16; 260];
    let initialized = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) } >= 0;
    let info = BROWSEINFOW {
        hwndOwner: owner as HWND,
        pszDisplayName: display_name.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NONEWFOLDERBUTTON | BIF_EDITBOX |
            if initialized { BIF_NEWDIALOGSTYLE } else { 0 },
        lpfn: Some(set_start),
        lParam: if start.len() > 1 { start.as_ptr() as isize } else { 0 },
        ..Default::default()
    };
    let item = unsafe { SHBrowseForFolderW(&info) };
    let mut path = vec![0u16; 32_768];
    let selected = !item.is_null() && unsafe { SHGetPathFromIDListEx(item, path.as_mut_ptr(), path.len() as u32, 0) } != 0;
    unsafe {
        CoTaskMemFree(item.cast());
        if initialized { CoUninitialize(); }
    }
    selected.then(|| {
        let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        PathBuf::from(OsString::from_wide(&path[..end]))
    })
}

#[cfg(not(windows))]
pub fn folder(_owner: isize, _start: &Path) -> Option<PathBuf> {
    None
}

/// Choose a Monkey Commander settings file to import.
pub fn settings_open(owner: isize) -> Option<PathBuf> {
    file_dialog(owner, false, false)
}

/// Choose where to export the settings; `.txt` is added when no extension is typed.
pub fn settings_save(owner: isize) -> Option<PathBuf> {
    file_dialog(owner, true, false)
}

pub fn freeze_crt_save(owner: isize) -> Option<PathBuf> {
    file_dialog(owner, true, true)
}

#[cfg(windows)]
fn file_dialog(owner: isize, save: bool, crt: bool) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter: Vec<u16> = if crt { "C64 cartridge (*.crt)\0*.crt\0\0" } else { tr!(
        "Настройки Monkey Commander (*.txt)\0*.txt\0Все файлы\0*.*\0\0",
        "Monkey Commander settings (*.txt)\0*.txt\0All files\0*.*\0\0"
    ) }
    .encode_utf16()
    .collect();
    let title = if crt {
        tr!("Сохранить снимок Wizball в CRT\0", "Freeze OneLoad64 Wizball to CRT\0")
    } else if save {
        tr!("Экспорт настроек Monkey Commander\0", "Export Monkey Commander settings\0")
    } else {
        tr!("Импорт настроек Monkey Commander\0", "Import Monkey Commander settings\0")
    };
    let title: Vec<u16> = title.encode_utf16().collect();
    let def_ext: Vec<u16> = if crt { "crt\0" } else { "txt\0" }.encode_utf16().collect();
    let mut buf = vec![0u16; 32_768];
    if save {
        let name = if crt { "Wizball-freeze.crt" } else { "monkey-commander-settings.txt" };
        for (i, c) in name.encode_utf16().enumerate() {
            buf[i] = c;
        }
    }
    let docs = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents")).filter(|d| d.is_dir());
    let dir_w: Option<Vec<u16>> = docs.map(|d| d.as_os_str().encode_wide().chain(Some(0)).collect());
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

#[cfg(not(windows))]
fn file_dialog(_owner: isize, _save: bool, _crt: bool) -> Option<PathBuf> {
    None
}
