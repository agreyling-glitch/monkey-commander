//! The short-lived setup process keeps the file manager running as the desktop user.
use std::{
    env,
    io,
    net::Ipv4Addr,
    process::Command,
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
        let result = crate::windows_script::command(include_str!("../installer/live-firewall.ps1"))?
            .env("MC_RULE_PROGRAM", env::current_exe()?)
            .env("MC_RULE_HOST", host)
            .env("MC_RULE_INDEX", index.to_string())
            .env("MC_RULE_PROFILE", profile)
            .env("MC_RULE_APPLY", if apply { "1" } else { "0" })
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
