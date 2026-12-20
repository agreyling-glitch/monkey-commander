//! Action Replay Professional v5. No REST key emulates the physical freezer.
//! Only advance from a recognised cartridge screen, never from a fixed delay.
use super::super::{Drive, MediaAction, MediaSource, MountMode, UltimateClient};
use crate::{d64, ftp::Remote};
use monkey_commander_domain::remote::Site;
use std::{
    io::{Read, Write},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const NAME: &str = "MCSAVE";
pub const DISK_SIZE: usize = 174848;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Waiting,
    Preparing,
    Writing,
    Verifying,
}
impl Stage {
    pub fn message(self) -> &'static str {
        match self {
            Self::Waiting => "Use the physical cartridge freezer now. Leave Action Replay open.",
            Self::Preparing => "Freezer detected · Preparing Drive A…",
            Self::Writing => {
                "Saving to Drive A · Allow up to five minutes. Leave the C64 controls alone."
            }
            Self::Verifying => "Verifying Action Replay backup…",
        }
    }
}

mod checkpoint;
use checkpoint::backup;
pub use checkpoint::{extract, validate_disk, validate_save};

fn completed(s: &str) -> bool {
    (s.contains("SAVING MCSAVE") || s.contains("SAVING 1MCSAVE")) && s.contains("PRESS A KEY")
}

fn screen(bytes: &[u8]) -> String {
    let text: String = bytes
        .chunks(40)
        .flat_map(|row| {
            row.iter()
                .map(|b| match b & 127 {
                    v @ 0..32 => char::from(v + 64),
                    v => char::from(v),
                })
                .chain(std::iter::once(' '))
        })
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn freezer(s: &str) -> bool {
    s.contains("ACTION REPLAY V5.0 PROFESSIONAL")
        && s.contains("F1 - BACKUP")
        && s.contains("F3 - RESTART")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detection {
    Startup,
    Fastload,
    Configured,
    Freezer,
    Unknown,
}

fn visible_cartridge(s: &str) -> Option<Detection> {
    if freezer(s) {
        Some(Detection::Freezer)
    } else if s.contains("ACTION REPLAY V5.0 PROFESSIONAL") && s.contains("F7 - INSTALL FASTLOAD") {
        Some(Detection::Startup)
    } else if s.contains("FASTLOAD V5.0") && s.contains("READY.") {
        Some(Detection::Fastload)
    } else {
        None
    }
}

fn startup_error(s: &str, shifted: bool) -> String {
    let reason = match visible_cartridge(s) {
        Some(Detection::Freezer) => "Action Replay opened the freezer instead of the startup menu.",
        Some(Detection::Startup) => "Action Replay did not install Fastload after F7.",
        _ if s.contains("READY.") => "C64 reached BASIC without confirmed Action Replay startup.",
        _ => "Action Replay v5 startup was not confirmed.",
    };
    let advice = if shifted {
        "Shift is active. Release Shift or Shift Lock, then choose Play with Action Replay again."
    } else {
        "Check the cartridge and release Shift Lock before retrying Play with Action Replay."
    };
    format!("{reason} {advice}")
}

// Require an unchanged source prompt before each send. A partial redraw resets
// the settling period. Never retry a filename, disk write or cartridge launch.
#[derive(Default)]
struct MenuRetry {
    sent: u8,
    since: Option<Duration>,
    next: Duration,
}
impl MenuRetry {
    fn ready(&mut self, now: Duration, source: bool) -> bool {
        if !source {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        self.sent < 3 && now >= self.next && now - since >= Duration::from_millis(180)
    }
    fn record(&mut self, now: Duration) {
        self.sent += 1;
        self.next = now + Duration::from_millis(1500);
        self.since = None;
    }
}

fn configured(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    name.starts_with("action replay") || name.starts_with("action_replay")
}
fn save_menu(s: &str) -> bool {
    freezer(s) || BackupKey::Standard.code(s).is_ok()
}

// Reading screen RAM during a long IEC write can coincide with a short
// second PRG despite a successful DOS status. Leave the bus alone for
// the interval tested on a 217-block v5 save. A full second PRG alone
// occupies 202 blocks. Keep the five-minute overall deadline.
fn quiet_seconds(prompt: &str) -> u64 {
    let blocks = prompt
        .split_once("C - DISK SAVE - STANDARD")
        .and_then(|(_, tail)| tail.split_whitespace().next())
        .and_then(|n| n.parse::<u16>().ok());
    if matches!(blocks, Some(1..=201)) {
        0
    } else {
        195
    }
}

fn standard(s: &str) -> bool {
    s.contains("ACTION REPLAY V5.2")
        && s.contains("F1 - DISK DEVICE: 8 F2")
        && s.contains("C - DISK SAVE - STANDARD")
        && s.contains("F - RESTART PROGRAM")
}

// Action Replay reads these via GETIN. Matrix taps become F2 and shifted
// letters under Shift Lock. Queue PETSCII directly without changing modifiers.
#[derive(Clone, Copy)]
enum BackupKey {
    Backup,
    Standard,
    Restart,
}
impl BackupKey {
    fn code(self, screen: &str) -> Result<u8, String> {
        let menu = standard(screen)
            && !screen.contains("FILENAME PLEASE")
            && !screen.contains("SAVING MCSAVE")
            && !screen.contains("PRESS A KEY");
        match self {
            Self::Backup if freezer(screen) => Ok(0x85), // F1
            Self::Standard if menu => Ok(b'C'),
            Self::Restart if menu => Ok(b'F'),
            _ => Err("Action Replay screen changed. Check the C64 before continuing.".into()),
        }
    }
}
fn download(file: &Remote) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    file.reader()
        .and_then(|r| r.take(DISK_SIZE as u64 + 1).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() != DISK_SIZE {
        return Err("Incomplete temporary D64".into());
    }
    Ok(data)
}
/// Match the four 8 KiB ROM banks and the v5 freezer menu used by the automation.
pub fn validate_cartridge(cart: &[u8]) -> Result<(), String> {
    let signature = b"ACTION REPLAY V5.";
    if cart.len() != 32896
        || !cart.starts_with(b"C64 CARTRIDGE   ")
        || cart[16..20] != 64u32.to_be_bytes()
        || cart[22..24] != [0, 1]
        || !cart[64..]
            .chunks_exact(8208)
            .enumerate()
            .all(|(bank, chip)| {
                chip.starts_with(b"CHIP")
                    && chip[4..8] == 8208u32.to_be_bytes()
                    && chip[10..12] == (bank as u16).to_be_bytes()
                    && chip[12..16] == [0x80, 0, 0x20, 0]
            })
        || !cart[64..]
            .windows(signature.len())
            .any(|s| s.eq_ignore_ascii_case(signature))
    {
        return Err("Choose an Action Replay Professional v5 CRT (32 KB ROM, type 1).".into());
    }
    Ok(())
}

pub fn check_program(prg: &[u8]) -> Result<(), String> {
    if !prg.starts_with(&[1, 8]) || !(8..=0xa000 - 0x801 + 2).contains(&prg.len()) {
        return Err(
            "Choose a single-load BASIC PRG starting at $0801 and ending below $A000.".into(),
        );
    }
    let next = u16::from_le_bytes([prg[2], prg[3]]) as usize;
    if next < 0x807 || next - 0x801 + 4 > prg.len() || prg[next - 0x801 + 1] != 0 {
        return Err("The PRG has no valid BASIC start line. Try normal Play.".into());
    }
    Ok(())
}
impl UltimateClient {
    /// A temporary CRT can override the configured cartridge. Only the full
    /// freezer screen is evidence that v5 is ready to accept backup keys.
    pub fn detect_action_replay(&self) -> Result<Detection, String> {
        if let Some(status) = visible_cartridge(&self.ar_screen()?) {
            return Ok(status);
        }
        Ok(
            if self
                .configured_cartridge()?
                .as_deref()
                .is_some_and(configured)
            {
                Detection::Configured
            } else {
                Detection::Unknown
            },
        )
    }

    pub fn check_replay_drive(&self) -> Result<(), String> {
        self.ar_drive("")
    }

    /// Games can repurpose KERNAL RAM, so cleared modifier flags alone
    /// cannot establish that a reset outside Monkey Commander occurred.
    pub fn startup_without_shift(&self) -> Result<bool, String> {
        if self.freeze_read(0x028d, 2)? != [0, 0] {
            return Ok(false);
        }
        let s = self.ar_screen()?;
        Ok(matches!(
            visible_cartridge(&s),
            Some(Detection::Startup | Detection::Fastload)
        ) || (s.contains("COMMODORE 64 BASIC") && s.contains("READY.")))
    }

    pub(super) fn ar_screen(&self) -> Result<String, String> {
        Ok(screen(&self.freeze_read(0x400, 1000)?))
    }
    fn ar_wait(
        &self,
        seconds: u64,
        expected: &str,
        accept: impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        let end = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < end {
            if accept(&self.ar_screen()?) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(if seconds > 30 { 900 } else { 240 }));
        }
        Err(format!(
            "Timed out waiting for {expected}. Check the C64 screen."
        ))
    }
    fn ar_drive(&self, expected: &str) -> Result<(), String> {
        let disks = self.drives()?;
        let a = disks
            .iter()
            .find(|d| {
                d.drive == Drive::A
                    && d.enabled
                    && d.bus_id == Some(8)
                    && d.model.as_deref() == Some("1541")
            })
            .ok_or("Enable Drive A as a 1541 on device 8.")?;
        if !a.image_file.eq_ignore_ascii_case(expected)
            || (expected.is_empty() && !a.image_path.is_empty())
        {
            return Err(if expected.is_empty() {
                "Eject the disk in Drive A before using Action Replay."
            } else {
                "The mounted disk changed. Automation stopped."
            }
            .into());
        }
        Ok(())
    }
    fn ar_check(&self) -> Result<(), String> {
        self.check_freeze_menu()?;
        if self.video_standard()?.current != "PAL" {
            return Err("Action Replay support currently requires PAL.".into());
        }
        self.ar_drive("")
    }
    pub(super) fn ar_type(&self, keys: &[u8]) -> Result<(), String> {
        if keys.len() > 10 || self.freeze_read(198, 1)? != [0] {
            return Err("C64 keyboard buffer busy.".into());
        }
        self.freeze_write(0x277, keys)?;
        self.freeze_write(198, &[keys.len() as u8])
    }
    fn ar_transition(
        &self,
        seconds: u64,
        source: impl Fn(&str) -> bool,
        destination: impl Fn(&str) -> bool,
        send: impl Fn(&str) -> Result<(), String>,
    ) -> Result<Option<u8>, String> {
        let start = Instant::now();
        let mut retry = MenuRetry::default();
        while start.elapsed() < Duration::from_secs(seconds) {
            let s = self.ar_screen()?;
            if destination(&s) {
                return Ok(None);
            }
            if retry.ready(start.elapsed(), source(&s)) && self.freeze_read(198, 1)? == [0] {
                let current = self.ar_screen()?;
                if source(&current) {
                    send(&current)?;
                    retry.record(start.elapsed());
                } else {
                    retry.ready(start.elapsed(), false);
                }
            }
            thread::sleep(Duration::from_millis(240));
        }
        Ok(Some(retry.sent))
    }

    fn ar_backup_key(
        &self,
        key: BackupKey,
        seconds: u64,
        expected: &str,
        accept: impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        if let Some(attempts) = self.ar_transition(
            seconds,
            |s| key.code(s).is_ok(),
            accept,
            |s| self.ar_type(&[key.code(s)?]),
        )? {
            return Err(format!(
                "Timed out waiting for {expected} after {attempts} key attempts. Check the C64 screen."
            ));
        }
        Ok(())
    }

    fn ar_startup(&self) -> Result<(), String> {
        // Never treat an old READY prompt left in screen RAM as a fresh launch.
        let startup = |s: &str| visible_cartridge(s) == Some(Detection::Startup);
        let fastload = |s: &str| visible_cartridge(s) == Some(Detection::Fastload);
        let end = Instant::now() + Duration::from_secs(9);
        while Instant::now() < end {
            if startup(&self.ar_screen()?) {
                if self
                    .ar_transition(8, startup, fastload, |s| {
                        if self.freeze_read(0x28d, 1)?[0] & 1 != 0 {
                            return Err(startup_error(s, true));
                        }
                        self.menu_tap(vec!["f7"])
                    })?
                    .is_none()
                {
                    return Ok(());
                }
                break;
            }
            thread::sleep(Duration::from_millis(240));
        }
        Err(startup_error(
            &self.ar_screen()?,
            self.freeze_read(0x28d, 1)?[0] & 1 != 0,
        ))
    }
    pub fn launch_action_replay(
        &self,
        site: &Site,
        cart: Vec<u8>,
        prg: &[u8],
    ) -> Result<(), String> {
        check_program(prg)?;
        validate_cartridge(&cart)?;
        Remote::open(site.clone(), "/Temp".into())
            .map_err(|e| format!("Connect to the Ultimate FTP service first. {e}"))?;
        let _guard = self.lock_mount_changes()?;
        self.ar_check()?;
        self.perform_media(
            MediaAction::RunCrt,
            &MediaSource::Memory {
                path: "ActionReplay.crt".into(),
                bytes: cart.into(),
            },
        )?;
        self.clear_sid();
        self.ar_startup()?;
        // run_prg replaces the resident cartridge. Load BASIC memory directly instead.
        self.run_basic_locked(prg)
    }

    /// Caller holds the media lock and has established an idle BASIC prompt.
    pub(super) fn run_basic_locked(&self, prg: &[u8]) -> Result<(), String> {
        check_program(prg)?;
        let data = &prg[2..];
        for (i, chunk) in data.chunks(4096).enumerate() {
            self.freeze_write(0x801 + (i * 4096) as u16, chunk)?
        }
        if self.freeze_read(0x801, data.len())? != data {
            return Err("PRG readback failed.".into());
        }
        let pointers = (0x801 + data.len() as u16).to_le_bytes().repeat(3);
        self.freeze_write(0x2d, &pointers)?;
        if self.freeze_read(0x2d, 6)? != pointers {
            return Err("BASIC pointer readback failed.".into());
        }
        self.ar_type(b"RUN\r")
    }

    /// The callback receives a standalone PRG or the entire verified
    /// DISK_SIZE-byte image when the loader depends on a second PRG.
    pub fn save_action_replay(
        &self,
        site: &Site,
        cancel: &AtomicBool,
        progress: impl Fn(Stage),
        store: impl FnOnce(&[u8]) -> Result<(), String>,
    ) -> Result<String, String> {
        self.ar_check()?;
        progress(Stage::Waiting);
        let end = Instant::now() + Duration::from_secs(90);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled waiting for the freezer.".into());
            }
            if save_menu(&self.ar_screen()?) {
                break;
            }
            if Instant::now() > end {
                return Err("Freezer menu not detected. Open Action Replay and retry.".into());
            }
            thread::sleep(Duration::from_millis(500));
        }
        let _guard = self.lock_mount_changes()?;
        self.ar_check()?;
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled waiting for the freezer.".into());
        }
        progress(Stage::Preparing);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let path = format!("/Temp/mc{stamp:x}.d64");
        let file = Remote::open(site.clone(), path.clone()).map_err(|e| e.to_string())?;
        if file.lstat().map_err(|e| e.to_string())?.is_some() {
            return Err("Temporary filename already in use.".into());
        }
        let blank = d64::checkpoint_image()?;
        let mut writer = file.writer().map_err(|e| e.to_string())?;
        writer
            .write_all(&blank)
            .and_then(|_| writer.finish())
            .map_err(|e| e.to_string())?;
        let mut started = false;
        let mut stored = false;
        let result = (|| -> Result<(), String> {
            if download(&file)? != blank || !save_menu(&self.ar_screen()?) {
                return Err("Disk or freezer screen changed.".into());
            }
            self.ar_drive("")?;
            self.perform_media(
                MediaAction::Mount {
                    drive: Drive::A,
                    mode: MountMode::ReadWrite,
                },
                &MediaSource::Device(path.clone()),
            )?;
            self.ar_drive(&path)?;
            self.ar_backup_key(BackupKey::Backup, 18, "the device 8 backup menu", standard)?;
            self.ar_backup_key(BackupKey::Standard, 6, "the filename prompt", |s| {
                standard(s) && s.ends_with("FILENAME PLEASE:")
            })?;
            self.ar_drive(&path)?;
            let quiet = quiet_seconds(&self.ar_screen()?);
            started = true;
            self.ar_type(format!("{NAME}\r").as_bytes())?;
            progress(Stage::Writing);
            thread::sleep(Duration::from_secs(quiet));
            self.ar_wait(300 - quiet, "the completed disk save", completed)?;
            if !self.ar_screen()?.contains("00, OK,00,00") {
                return Err("Drive A reported a save error.".into());
            }
            progress(Stage::Verifying);
            // DOS can report OK before FTP sees the last sectors.
            let split = self.ar_screen()?.contains("SAVING 1MCSAVE");
            let deadline = Instant::now() + Duration::from_secs(30);
            let (bytes, checkpoint) = loop {
                thread::sleep(Duration::from_secs(2));
                self.ar_drive(&path)?;
                let bytes = download(&file)?;
                let check = backup(&bytes, split).and_then(|save| {
                    thread::sleep(Duration::from_millis(750));
                    if download(&file)? != bytes {
                        return Err("Disk is still changing.".into());
                    }
                    Ok(save)
                });
                match check {
                    Ok(save) => break (bytes, save),
                    Err(e) if Instant::now() >= deadline => return Err(e),
                    Err(_) => continue,
                }
            };
            self.ar_eject(&path)?;
            if download(&file)? != bytes {
                return Err("Disk changed after eject. No checkpoint created.".into());
            }
            store(&checkpoint)?;
            stored = true;
            file.remove_file().map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(e) = result {
            if stored {
                return Ok(format!(
                    "Saved. Check Drive A and {path} before resuming manually. {e}"
                ));
            }
            if !started {
                if self.ar_drive(&path).is_ok() {
                    let _ = self.ar_eject(&path);
                }
                if self.ar_drive("").is_ok() && download(&file).is_ok_and(|d| d == blank) {
                    let _ = file.remove_file();
                }
            }
            return Err(format!(
                "{e} {}",
                if started {
                    format!("Temporary disk retained at {path}.")
                } else {
                    String::new()
                }
            ));
        }
        let resume = (|| -> Result<(), String> {
            let s = self.ar_screen()?;
            if !completed(&s) {
                return Err("Screen changed.".into());
            }
            self.menu_tap(vec!["space"])?;
            self.ar_wait(7, "Restart program", |s| {
                standard(s) && !s.contains("PRESS A KEY")
            })?;
            self.ar_backup_key(BackupKey::Restart, 7, "the backup menu to close", |s| {
                !s.contains("ACTION REPLAY V5.") && !s.contains("BACKUP MENU")
            })
        })();
        Ok(match resume {
            Ok(()) => "Saved · Backup menu closed".into(),
            Err(e) => format!("Saved · Resume manually. {e}"),
        })
    }
    fn ar_eject(&self, path: &str) -> Result<(), String> {
        self.ar_drive(path)?;
        self.put_machine_or_drive_command("drives/a:remove", false)?;
        self.mount_history.lock().unwrap()[Drive::A as usize] = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_backup_wait_and_menu_retry() {
        let menu = "ACTION REPLAY V5.2 F1 - DISK DEVICE: 8 F2 C - DISK SAVE - STANDARD 217 F - RESTART PROGRAM";
        assert!(save_menu(menu));
        assert!(!save_menu(&format!("{menu} FILENAME PLEASE:")));
        assert!(!save_menu(&format!("{menu} SAVING MCSAVE PRESS A KEY")));
        assert_eq!(quiet_seconds(menu), 195);
        assert_eq!(quiet_seconds(&menu.replace("217", "107")), 0);
        assert_eq!(quiet_seconds(&menu.replace("217", "202")), 195);
        assert_eq!(quiet_seconds(&menu.replace("217", "?")), 195);
    }

    #[test]
    fn cartridge_startup_distinguishes_basic_freezer_and_fastload() {
        let boot = "ACTION REPLAY V5.0 PROFESSIONAL F7 - INSTALL FASTLOAD";
        assert_eq!(visible_cartridge(boot), Some(Detection::Startup));
        assert_eq!(
            visible_cartridge("FASTLOAD V5.0 READY."),
            Some(Detection::Fastload)
        );
        assert_eq!(visible_cartridge("READY."), None);
        assert_eq!(visible_cartridge("FASTLOAD V5.0"), None);
        assert_eq!(
            visible_cartridge("ACTION REPLAY V5.0 PROFESSIONAL F1 - BACKUP F3 - RESTART"),
            Some(Detection::Freezer)
        );
        assert!(startup_error("READY.", true).contains("Shift is active"));
        assert!(!startup_error("READY.", false).contains("Shift is active"));
    }

    #[test]
    fn retries_require_a_stable_menu_and_stop_after_three_sends() {
        let mut retry = MenuRetry::default();
        let ms = Duration::from_millis;
        assert!(!retry.ready(ms(0), true));
        assert!(retry.ready(ms(240), true));
        retry.record(ms(240));
        assert!(!retry.ready(ms(500), true));
        assert!(!retry.ready(ms(1600), true));
        assert!(!retry.ready(ms(1800), false));
        assert!(!retry.ready(ms(2000), true));
        assert!(retry.ready(ms(2240), true));
        retry.record(ms(2240));
        assert!(!retry.ready(ms(2500), true));
        assert!(retry.ready(ms(4000), true));
        retry.record(ms(4000));
        assert!(!retry.ready(ms(4500), true));
        assert!(!retry.ready(ms(9000), true));
    }

    #[test]
    fn backup_queues_unshifted_petscii_only_at_the_expected_prompt() {
        let frozen = "ACTION REPLAY V5.0 PROFESSIONAL F1 - BACKUP F3 - RESTART";
        let menu = "ACTION REPLAY V5.2 F1 - DISK DEVICE: 8 F2 C - DISK SAVE - STANDARD F - RESTART PROGRAM";
        assert_eq!(BackupKey::Backup.code(frozen).unwrap(), 0x85);
        assert_eq!(BackupKey::Standard.code(menu).unwrap(), 0x43);
        assert_eq!(BackupKey::Restart.code(menu).unwrap(), 0x46);
        assert!(BackupKey::Backup.code(menu).is_err());
        for key in [BackupKey::Standard, BackupKey::Restart] {
            assert!(key.code(frozen).is_err());
            assert!(key.code(&menu.replace(": 8", ": 9")).is_err());
            for prompt in ["FILENAME PLEASE:", "SAVING MCSAVE", "PRESS A KEY"] {
                assert!(key.code(&format!("{menu} {prompt}")).is_err());
            }
        }
    }

    #[test]
    fn configured_name_is_only_a_hint() {
        assert!(configured("Action Replay Professional (U*"));
        assert!(configured("ACTION_REPLAY_V5.CRT"));
        assert!(!configured("Retro Replay"));
        assert!(!freezer("ACTION REPLAY V5.0 PROFESSIONAL"));
    }

    #[test]
    fn detects_the_physical_freezer_and_standard_menu_only() {
        let mut bytes = [32; 1000];
        for (row, line) in [
            "ACTION REPLAY V5.0  PROFESSIONAL",
            "F1 - BACKUP  F3 - RESTART",
        ]
        .iter()
        .enumerate()
        {
            for (i, b) in line.bytes().enumerate() {
                bytes[row * 40 + i] = if b.is_ascii_uppercase() {
                    b - 64 | 128
                } else {
                    b
                };
            }
        }
        assert!(freezer(&screen(&bytes)));
        assert!(!freezer(
            "ACTION REPLAY V5.0 PROFESSIONAL F7 - INSTALL FASTLOAD"
        ));
        let text = "ACTION REPLAY V5.2 F1 - DISK DEVICE: 8 F2 C - DISK SAVE - STANDARD F - RESTART PROGRAM";
        assert!(standard(text));
        assert!(!standard(&text.replace(": 8", ": 9")));
        assert!(!standard(&text.replace("STANDARD", "TURBO")));
    }

    #[test]
    fn verifies_v5_banks_and_menu_signature() {
        let mut crt = vec![0; 32896];
        crt[..16].copy_from_slice(b"C64 CARTRIDGE   ");
        crt[19] = 64;
        crt[23] = 1;
        for (i, chip) in crt[64..].chunks_exact_mut(8208).enumerate() {
            chip[..16].copy_from_slice(&[
                67, 72, 73, 80, 0, 0, 32, 16, 0, 0, 0, i as u8, 128, 0, 32, 0,
            ]);
        }
        assert!(validate_cartridge(&crt).is_err());
        let menu = b"ACTION REPLAY V5.0";
        crt[80..80 + menu.len()].copy_from_slice(menu);
        validate_cartridge(&crt).unwrap();
        crt[75] = 3;
        assert!(validate_cartridge(&crt).is_err());
        assert!(validate_cartridge(&crt[..64]).is_err());
    }

    #[test]
    fn rejects_incompatible_loaders_and_incomplete_disks() {
        let line = b"\x01\x08\x0b\x08\x0a\x00\x9e2061\x00\x00\x00\x60";
        assert!(check_program(line).is_ok());
        assert!(check_program(&line[..10]).is_err());
        assert!(check_program(&[1, 8, 255, 255, 0, 0, 0, 0]).is_err());
        assert!(check_program(&[0x14, 3, 0, 0, 0, 0, 0, 0]).is_err());
        assert!(validate_save(b"corrupt").is_err());
        let blank = d64::checkpoint_image().unwrap();
        assert_eq!(blank.len(), DISK_SIZE);
        assert!(d64::parse_directory(&blank).unwrap().entries.is_empty());
        assert!(extract(&blank, NAME).is_err());
        assert!(extract(&blank[..100], NAME).is_err());
    }
}
