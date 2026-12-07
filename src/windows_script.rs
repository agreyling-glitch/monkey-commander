use base64::prelude::{BASE64_STANDARD, Engine as _};
use std::{
    ffi::OsString,
    io,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::Command,
};
use windows_sys::Win32::System::{
    SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW,
};

pub fn command(script: &str) -> io::Result<Command> {
    let mut dir = [0u16; 32768];
    let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32) } as usize;
    if n == 0 || n >= dir.len() {
        return Err(io::Error::last_os_error());
    }
    let powershell = PathBuf::from(OsString::from_wide(&dir[..n]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe");
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut command = Command::new(powershell);
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-EncodedCommand",
        ])
        .arg(BASE64_STANDARD.encode(bytes))
        .creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}
