//! The short-lived setup process keeps the file manager running as the desktop user.
use base64::prelude::{BASE64_STANDARD, Engine as _};
use std::{
    env,
    ffi::OsString,
    io,
    net::Ipv4Addr,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::Command,
};
use windows_sys::Win32::System::{
    SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW,
};

pub fn open(host: &str) -> io::Result<()> {
    Command::new(env::current_exe()?)
        .args(["--configure-firewall", host])
        .spawn()?;
    Ok(())
}

pub fn handle_command() -> Option<i32> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let command = args.first()?.to_str()?;
    let apply = match command {
        "--configure-firewall" => false,
        "--apply-live-firewall" => true,
        _ => return None,
    };
    let host = args.get(1).and_then(|s| s.to_str()).unwrap_or("");
    let (index, profile) = if apply {
        let index = args
            .get(2)
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<u32>().ok());
        let profile = args.get(3).and_then(|s| s.to_str());
        if args.len() != 4
            || host.parse::<Ipv4Addr>().is_err()
            || index.is_none()
            || !matches!(profile, Some("Public" | "Private" | "Domain"))
        {
            return Some(2);
        }
        (index.unwrap(), profile.unwrap())
    } else {
        (0, "")
    };
    let run = || -> io::Result<i32> {
        let mut dir = [0u16; 32768];
        let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32) } as usize;
        if n == 0 || n >= dir.len() {
            return Err(io::Error::last_os_error());
        }
        let powershell = PathBuf::from(OsString::from_wide(&dir[..n]))
            .join(r"WindowsPowerShell\v1.0\powershell.exe");
        let script = include_str!("../installer/live-firewall.ps1");
        let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let result = Command::new(powershell)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-STA",
                "-EncodedCommand",
            ])
            .arg(BASE64_STANDARD.encode(bytes))
            .env("MC_RULE_PROGRAM", env::current_exe()?)
            .env("MC_RULE_HOST", host)
            .env("MC_RULE_INDEX", index.to_string())
            .env("MC_RULE_PROFILE", profile)
            .env("MC_RULE_APPLY", if apply { "1" } else { "0" })
            .creation_flags(CREATE_NO_WINDOW)
            .status()?;
        Ok(result.code().unwrap_or(1))
    };
    Some(run().unwrap_or_else(|err| {
        let msg: Vec<_> = format!("Could not open Windows Firewall setup: {err}\0")
            .encode_utf16()
            .collect();
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                msg.as_ptr(),
                windows_sys::core::w!("Monkey Commander"),
                windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
            );
        }
        1
    }))
}
