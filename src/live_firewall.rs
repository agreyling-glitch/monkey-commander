//! Only the short-lived rule writer runs as administrator. The installer owns
//! its standalone dialogs, while Live View reviews the scope in the viewer.
use std::{
    env, io,
    net::Ipv4Addr,
    process::{Child, Stdio},
    time::{Duration, Instant},
};

/// A rule lookup cannot establish that Windows dropped a particular packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finding {
    Missing,
    Configured,
    NotRequired,
    Managed,
    Unknown,
}

impl Finding {
    fn from_code(code: Option<i32>) -> Self {
        match code {
            Some(10) => Self::Missing,
            Some(11) => Self::Configured,
            Some(12) => Self::NotRequired,
            Some(13) => Self::Managed,
            _ => Self::Unknown,
        }
    }
}

#[derive(Default)]
pub enum Status {
    #[default]
    Idle,
    Checking(Child, Instant),
    Checked(Finding),
}

impl Status {
    /// Only run the read-only check for a silent receiver, once per stream.
    pub fn poll(&mut self, peer: Option<Ipv4Addr>) {
        match self {
            Self::Idle => {
                let Some(peer) = peer else { return };
                if peer.is_loopback() {
                    *self = Self::Checked(Finding::NotRequired);
                    return;
                }
                *self = match check(peer) {
                    Ok(child) => Self::Checking(child, Instant::now()),
                    Err(_) => Self::Checked(Finding::Unknown),
                };
            }
            Self::Checking(child, since) => {
                let result = match child.try_wait() {
                    Ok(Some(status)) => Finding::from_code(status.code()),
                    Ok(None) if peer.is_some() && since.elapsed() < Duration::from_secs(10) => {
                        return;
                    }
                    _ => Finding::Unknown,
                };
                *self = Self::Checked(result);
            }
            Self::Checked(_) => {}
        }
    }
}

impl Drop for Status {
    fn drop(&mut self) {
        if let Self::Checking(child, _) = self {
            let _ = child.kill();
        }
    }
}

fn check(peer: Ipv4Addr) -> io::Result<Child> {
    crate::windows_script::command(include_str!("../installer/check-live-firewall.ps1"))?
        .env("MC_RULE_PROGRAM", env::current_exe()?)
        .env("MC_RULE_HOST", peer.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct Review {
    pub address: Ipv4Addr,
    pub interface: String,
    pub index: u32,
    pub profile: String,
    pub program: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ApplyResult {
    Applied,
    Cancelled,
}

pub fn parse_address(s: &str) -> Option<Ipv4Addr> {
    let address = s.trim().parse::<Ipv4Addr>().ok()?;
    (!matches!(address.octets()[0], 0 | 127 | 224..=255)).then_some(address)
}

fn setup_command(
    mode: &str,
    host: &str,
    index: u32,
    profile: &str,
) -> io::Result<std::process::Command> {
    let mut cmd = crate::windows_script::command(include_str!("../installer/live-firewall.ps1"))?;
    cmd.env("MC_RULE_PROGRAM", env::current_exe()?)
        .env("MC_RULE_HOST", host)
        .env("MC_RULE_INDEX", index.to_string())
        .env("MC_RULE_PROFILE", profile)
        .env("MC_RULE_MODE", mode);
    Ok(cmd)
}

fn failure(output: &[u8], fallback: &str) -> String {
    let message = String::from_utf8_lossy(output);
    if message.trim().is_empty() {
        fallback.to_owned()
    } else {
        message.trim().to_owned()
    }
}

/// Resolve the wired address, adapter and profile without making any changes.
/// Run this and apply() on a worker, never on the UI thread.
pub fn review(host: &str) -> Result<Review, String> {
    let output = setup_command("review", host.trim(), 0, "")
        .and_then(|mut cmd| cmd.output())
        .map_err(|err| format!("Cannot check the network connection: {err}"))?;
    if !output.status.success() {
        return Err(failure(
            &output.stdout,
            "Windows could not determine the network connection.",
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|_| "Windows returned an invalid network connection.".to_owned())
}

fn apply_result(code: Option<i32>, output: &[u8]) -> Result<ApplyResult, String> {
    match code {
        Some(0) => Ok(ApplyResult::Applied),
        Some(1223) => Ok(ApplyResult::Cancelled), // ERROR_CANCELLED from the UAC prompt
        _ => Err(failure(
            output,
            "Windows could not update the firewall rules.",
        )),
    }
}

/// Called only after the user approves the displayed scope. The executable
/// launched with RunAs is always this program, never a path from the form.
pub fn apply(review: &Review) -> Result<ApplyResult, String> {
    let output = setup_command(
        "confirm",
        &review.address.to_string(),
        review.index,
        &review.profile,
    )
    .and_then(|mut cmd| {
        cmd.env("MC_RULE_INTERFACE", &review.interface)
            .env("MC_RULE_REVIEWED_PROGRAM", &review.program)
            .output()
    })
    .map_err(|err| format!("Cannot start firewall setup: {err}"))?;
    apply_result(output.status.code(), &output.stdout)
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
            || parse_address(host).is_none()
            || !matches!(index, Some(1..))
            || !matches!(profile, Some("Public" | "Private" | "Domain"))
        {
            return Some(2);
        }
        (index.unwrap(), profile.unwrap())
    } else {
        (0, "")
    };
    let mode = if apply { "apply" } else { "installer" };
    let run = setup_command(mode, host, index, profile)
        .and_then(|mut cmd| cmd.status())
        .map(|status| status.code().unwrap_or(1));
    Some(run.unwrap_or_else(|err| {
        if apply {
            return 1; // The calling viewer or installer reports the failure.
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_only_accepts_a_single_canonical_unicast_ipv4_address() {
        assert_eq!(
            parse_address(" 192.168.1.64 "),
            Some(Ipv4Addr::new(192, 168, 1, 64))
        );
        for invalid in [
            "",
            "ultimate",
            "10.1",
            "10.0.0.01",
            "0.1.2.3",
            "127.1.2.3",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "192.168.0.0/24",
            "10.0.0.2,10.0.0.3",
        ] {
            assert_eq!(parse_address(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn only_success_marks_rules_ready_and_cancellation_is_distinct() {
        assert_eq!(apply_result(Some(0), b""), Ok(ApplyResult::Applied));
        assert_eq!(apply_result(Some(1223), b""), Ok(ApplyResult::Cancelled));
        assert_eq!(
            apply_result(Some(3), b"Network changed.\r\n").unwrap_err(),
            "Network changed."
        );
        assert!(apply_result(None, b"").is_err());
    }
}
