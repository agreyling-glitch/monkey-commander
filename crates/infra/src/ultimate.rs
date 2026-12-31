//! Blocking client for the Ultimate firmware's documented HTTP API.
//! <https://1541u-documentation.readthedocs.io/en/latest/api/api_calls.html>

pub mod audio;
pub mod access;
pub mod configuration;
pub mod lighting;
pub mod firmware;
mod compatibility;
pub use compatibility::Feature;
pub mod sound;
mod disk_set;
mod performance;
pub use performance::{Performance, PerformanceChange, PerformanceOption};
mod discovery;
pub mod wake;
pub use discovery::{DiscoveredDevice, discover, discover_on_port};
mod freeze;
pub use freeze::{monkey, CheckpointMemory, FroggerMemory, NativeGame, action_replay, frogger_checkpoint, wizball_checkpoint};
mod hucky;
mod sid;
pub mod keyboard;
mod basic;
pub mod menu;
pub mod reu;
pub mod live;
mod mounted;
mod playback;
pub mod recording;
mod stream_socket;
pub mod video;
pub use disk_set::{LibraryDiskAction, is_disk_set_image};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::net::Ipv6Addr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use ureq::http::{HeaderValue, Response};
use ureq::{Agent, Body, RequestBuilder};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DeviceInfo {
    pub unique_id: Option<String>,
    #[serde(default)]
    pub product: String,
    #[serde(default)]
    pub firmware_version: String,
    pub fpga_version: Option<String>,
    pub core_version: Option<String>,
    pub git_commit_hash: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    A,
    B,
}

impl Drive {
    fn id(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveModel {
    D1541,
    D1571,
    D1581,
}

impl DriveModel {
    pub fn name(&self) -> &'static str {
        match self {
            Self::D1541 => "1541",
            Self::D1571 => "1571",
            Self::D1581 => "1581",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveControl {
    Power(bool),
    Reset,
    Model(DriveModel),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveStatus {
    pub model: Option<String>,
    pub drive: Drive,
    pub enabled: bool,
    pub bus_id: Option<u8>,
    pub image_file: String,
    pub image_path: String,
}

#[derive(Deserialize)]
struct DriveData {
    #[serde(rename = "type")]
    model: Option<serde_json::Value>,
    enabled: bool,
    bus_id: Option<u8>,
    image_file: Option<String>,
    image_path: Option<String>,
}

impl DriveData {
    fn into_status(self, drive: Drive) -> DriveStatus {
        DriveStatus {
            drive,
            enabled: self.enabled,
            bus_id: self.bus_id,
            model: self.model.and_then(|value| match value {
                serde_json::Value::String(name) => Some(name),
                serde_json::Value::Number(n) => Some(n.to_string()),
                _ => None,
            }),
            image_file: self.image_file.unwrap_or_default(),
            image_path: self.image_path.unwrap_or_default(),
        }
    }
}

#[derive(Deserialize)]
struct Slots {
    a: Option<DriveData>,
    b: Option<DriveData>,
    // Optional IEC/printer reports vary by firmware. Decode them separately
    // so an unsupported report does not hide the floppy controls.
    #[serde(rename = "IEC Drive", alias = "softiec")]
    iec: Option<serde_json::Value>,
    #[serde(rename = "Printer Emulation", alias = "printer")]
    printer: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct DriveList {
    drives: Vec<Slots>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IecPartition {
    pub id: u8,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IecStatus {
    pub enabled: Option<bool>,
    pub bus_id: Option<u8>,
    #[serde(rename = "type")]
    pub device_type: Option<String>,
    pub last_error: Option<String>,
    #[serde(default)]
    pub partitions: Vec<IecPartition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PrinterStatus {
    pub enabled: Option<bool>,
    pub bus_id: Option<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeripheralStatus {
    pub drives: Vec<DriveStatus>,
    pub iec: Option<IecStatus>,
    pub printer: Option<PrinterStatus>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MountMode {
    #[default]
    ReadOnly,
    ReadWrite,
    Temporary,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaSource {
    Memory { path: PathBuf, bytes: std::sync::Arc<[u8]> },
    Local(PathBuf),
    Device(String),
    FtpWrapped(PathBuf),
    TapecartGame(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MachineAction {
    Pause,
    Resume,
    Reset,
    Reboot,
    PowerOff,
    MenuButton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineReply {
    Accepted,
    /// A power-off can disconnect before the firmware acknowledges the command.
    Unconfirmed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    RunPrg,
    RunCrt,
    PlaySid,
    PlayMod,
    Mount { drive: Drive, mode: MountMode },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidControl {
    Previous,
    PauseResume,
    Next,
    FastForward,
    Stop,
}

const MAX_P00: usize = 26 + 2 + 65536;

/// PC64 wraps the PRG (including its load address) in a 26-byte header.
pub fn p00_program(bytes: &[u8]) -> Result<&[u8], String> {
    if !(29..=MAX_P00).contains(&bytes.len()) || !bytes.starts_with(b"C64File\0")
        || bytes[25] != 0
    {
        return Err("Invalid or incomplete PC64 P00 program.".into());
    }
    Ok(&bytes[26..])
}

impl MediaAction {
    pub fn for_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "prg" | "p00" => Some(Self::RunPrg),
            "crt" | "bin" => Some(Self::RunCrt),
            "sid" => Some(Self::PlaySid),
            "mod" => Some(Self::PlayMod),
            "d64" | "d71" | "d81" | "g64" | "g71" | "g81" => Some(Self::Mount {
                drive: Drive::A,
                mode: MountMode::ReadOnly,
            }),
            _ => None,
        }
    }
}

/// A recording and a video standard change must never overlap on this device.
pub struct VideoStandardGuard(std::sync::Arc<AtomicBool>);

impl Drop for VideoStandardGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

// Display metadata only. Never substitute an upload name for a device path.
#[derive(Clone, PartialEq)]
struct MountRecord {
    source: String,
    mode: MountMode,
    pending_upload: Option<std::time::Instant>,
    alias: Option<(String, String)>,
}

impl MountRecord {
    fn matches(&self, disk: &DriveStatus) -> bool {
        match &self.alias {
            Some((path, file)) => disk.enabled && disk.image_path == *path && disk.image_file == *file,
            None => disk.matches_mount_record(&self.source),
        }
    }

    fn observe(&mut self, disk: &DriveStatus) -> bool {
        // Only bind a generated filename on the first refresh after our own
        // upload. A later disk change invalidates the association.
        if let Some(start) = self.pending_upload.take()
            && start.elapsed() < Duration::from_secs(30)
            && disk.enabled
            && disk.device_image().is_none()
            && let Some(name) = disk.image_file.rsplit('/').next()
            && let Some(number) = name.to_ascii_lowercase().strip_prefix("temp")
            && number.len() == 4 && number.bytes().all(|b| b.is_ascii_hexdigit())
        {
            self.alias = Some((disk.image_path.clone(), disk.image_file.clone()));
        }
        self.matches(disk)
    }
}

// Separate windows can open independent clients for the same Ultimate.
// Keep launch history in this process only, keyed by the device URL.
type CartridgeHistory = Mutex<std::collections::HashMap<String, String>>;
static TEMPORARY_CARTRIDGES: std::sync::LazyLock<CartridgeHistory> =
    std::sync::LazyLock::new(Default::default);

pub struct UltimateClient {
    epoch: u64,
    observed: std::sync::atomic::AtomicU8,
    device_id: std::sync::OnceLock<String>,
    pub(crate) protection: Mutex<Option<crate::safety::DeviceDetails>>,
    pub(crate) identity_probe: Mutex<()>,
    agent: Agent,
    base: String,
    password: Option<HeaderValue>,
    compatibility: compatibility::Compatibility,
    mount_changes: Mutex<()>,
    // Firmware reports the mounted path but omits protection. Never infer it from saved preferences.
    mount_history: Mutex<[Option<MountRecord>; 2]>,
    video_stream: Mutex<()>,
    video_standard_busy: std::sync::Arc<AtomicBool>,
    joystick_held: Mutex<[u8; 2]>,
    mouse_attached: Mutex<bool>,
    keyboard_held: Mutex<Vec<&'static str>>,
    sid_loaded: AtomicBool,
    subtunes: Mutex<Option<sid::Subtunes>>,
}

#[cfg(any(windows, target_os = "linux"))]
mod live_handoff;

#[derive(Deserialize)]
pub struct ChoiceSetting {
    pub current: String,
    pub values: Vec<String>,
}

pub type JoystickSetting = ChoiceSetting;

impl UltimateClient {
    pub(crate) fn endpoint(host: &str, http_port: u16) -> Result<String, String> {
        if http_port == 0 {
            return Err("Enter an HTTP port between 1 and 65535.".into());
        }
        let host = host.trim();
        let unbracketed = host
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(host);
        let authority = if let Ok(ipv6) = unbracketed.parse::<Ipv6Addr>() {
            format!("[{ipv6}]")
        } else if !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            host.to_owned()
        } else {
            return Err("Enter a device hostname or IP address.".into());
        };
        Ok(format!("http://{authority}:{http_port}/v1"))
    }

    pub fn new(host: &str, http_port: u16, password: &str) -> Result<Self, String> {
        let base = Self::endpoint(host, http_port)?;
        let password = if password.is_empty() {
            None
        } else {
            let mut header = HeaderValue::from_bytes(password.as_bytes())
                .map_err(|_| "The network password contains an invalid HTTP header character.")?;
            header.set_sensitive(true);
            Some(header)
        };
        // Device credentials and media must go directly to the selected machine.
        let epoch = access::epoch();
        let agent = Agent::config_builder()
            .middleware(access::Guard(epoch))
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        Ok(Self {
            epoch,
            observed: Default::default(),
            agent,
            base,
            password,
            compatibility: Default::default(),
            device_id: Default::default(),
            protection: Mutex::default(),
            identity_probe: Mutex::default(),
            mount_changes: Mutex::new(()),
            mount_history: Mutex::default(),
            video_stream: Mutex::new(()),
            video_standard_busy: Default::default(),
            joystick_held: Mutex::default(),
            mouse_attached: Mutex::default(),
            keyboard_held: Mutex::new(Vec::new()),
            sid_loaded: AtomicBool::new(false),
            subtunes: Mutex::new(None),
        })
    }

    pub(crate) fn safety_key(&self) -> String { self.base.to_ascii_lowercase() }

    fn headers<B>(&self, request: RequestBuilder<B>) -> RequestBuilder<B> {
        let request = request.header("Accept", "application/json");
        match &self.password {
            Some(value) => request.header("X-Password", value.clone()),
            None => request,
        }
    }

    fn get<T: DeserializeOwned>(&self, route: &str) -> Result<T, String> {
        let request = self.agent.get(format!("{}/{route}", self.base));
        read_response(self.headers(request).call())
    }

    pub(crate) fn probe_endpoint(&self, endpoint: &str) -> Result<DeviceInfo, String> {
        let request = self
            .headers(self.agent.get(format!("{endpoint}/info")))
            .config()
            .timeout_global(Some(Duration::from_secs(5)))
            .build();
        let info: DeviceInfo = read_response(request.call())?;
        if info.product.trim().is_empty() {
            return Err("Missing Ultimate product name".into());
        }
        Ok(info)
    }

    pub fn probe_identity(&self) -> Result<DeviceInfo, String> {
        self.probe_endpoint(&self.base)
    }

    pub(crate) fn cache_identity(&self, id: &str) {
        let _ = self.device_id.set(id.to_owned());
    }

    pub fn info(&self) -> Result<DeviceInfo, String> {
        let info: DeviceInfo = self.get("info")?;
        self.observe_identity(&info)?;
        if let Some(id) = crate::safety::device_id(&info) {
            self.cache_identity(id);
        }
        Ok(info)
    }

    /// Identity learned by normal background firmware discovery, without UI-thread I/O.
    pub fn cached_device_id(&self) -> Option<&str> {
        self.device_id.get().map(String::as_str)
    }

    pub fn api_version(&self) -> Result<String, String> {
        #[derive(Deserialize)]
        struct Version {
            version: String,
        }
        Ok(self.get::<Version>("version")?.version)
    }

    /// Read the configured cartridge, independently of any temporary CRT currently running.
    pub fn configured_cartridge(&self) -> Result<Option<String>, String> {
        let config: serde_json::Value =
            self.get("configs/C64%20and%20Cartridge%20Settings/Cartridge")?;
        let current = config
            .pointer("/C64 and Cartridge Settings/Cartridge/current")
            .and_then(serde_json::Value::as_str)
            .ok_or("The Ultimate did not report the configured cartridge setting.")?;
        Ok((!current.is_empty()).then(|| current.to_owned()))
    }

    const SYSTEM_MODE: &'static str = "configs/U64%20Specific%20Settings/System%20Mode";
    pub const VIDEO_STANDARDS: [&'static str; 2] = ["PAL", "NTSC"];

    pub fn video_standard(&self) -> Result<ChoiceSetting, String> {
        let config: serde_json::Value = self.get(Self::SYSTEM_MODE)?;
        serde_json::from_value(config["U64 Specific Settings"]["System Mode"].clone())
            .map_err(|_| "Video standard settings are unavailable.".into())
    }

    pub fn video_standard_busy(&self) -> bool {
        self.video_standard_busy.load(Ordering::Acquire)
    }

    pub fn hold_video_standard(&self) -> Result<VideoStandardGuard, String> {
        self.video_standard_busy.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "Video standard is locked by a recording or a mode change.".to_string())?;
        Ok(VideoStandardGuard(self.video_standard_busy.clone()))
    }

    pub fn set_video_standard(&self, mode: &str) -> Result<(), String> {
        let _guard = self.hold_video_standard()?;
        if !Self::VIDEO_STANDARDS.contains(&mode) { return Err("Unknown video standard.".into()); }
        self.put_machine_or_drive_command(&format!("{}?value={mode}", Self::SYSTEM_MODE), false).map(|_| ())
    }

    const JOYSTICK_SETTING: &'static str = "configs/U64%20Specific%20Settings/Joystick%20Swapper";

    pub const JOYSTICK_MODES: [&'static str; 4] = ["Normal", "Swapped", "WASD Port 1", "WASD Port 2"];

    pub fn joystick_mode(&self) -> Result<JoystickSetting, String> {
        let config: serde_json::Value = self.get(Self::JOYSTICK_SETTING)?;
        let setting: JoystickSetting = serde_json::from_value(config["U64 Specific Settings"]["Joystick Swapper"].clone())
            .map_err(|_| "Joystick port settings are unavailable.".to_owned())?;
        Ok(setting)
    }

    pub fn set_joystick_mode(&self, mode: &str) -> Result<(), String> {
        if !Self::JOYSTICK_MODES.contains(&mode) { return Err("Unknown joystick mode.".into()); }
        let value = mode.replace(' ', "%20");
        self.put_machine_or_drive_command(&format!("{}?value={value}", Self::JOYSTICK_SETTING), false).map(|_| ())
    }

    pub fn drives(&self) -> Result<Vec<DriveStatus>, String> {
        Ok(self.peripherals()?.drives)
    }

    pub fn peripherals(&self) -> Result<PeripheralStatus, String> {
        // A status request started before an upload cannot identify its new disk.
        let before = self.mount_history.lock().unwrap().clone();
        let list: DriveList = self.get("drives")?;
        let mut result = PeripheralStatus::default();
        for slot in list.drives {
            if let Some(iec) = slot.iec {
                result.iec = serde_json::from_value(iec).ok();
            }
            if let Some(printer) = slot.printer {
                result.printer = serde_json::from_value(printer).ok();
            }
            for (drive, data) in [(Drive::A, slot.a), (Drive::B, slot.b)] {
                if let Some(data) = data {
                    result.drives.push(data.into_status(drive));
                }
            }
        }
        let mut history = self.mount_history.lock().unwrap();
        for drive in [Drive::A, Drive::B] {
            let last = &mut history[drive as usize];
            if *last != before[drive as usize] { continue; }
            if let Some(record) = last
                && !result.drives.iter().any(|d| d.drive == drive && record.observe(d)) {
                *last = None;
            }
        }
        Ok(result)
    }

    /// Serialize mounts, ejections and machine resets with the FTP worker's final mount check and
    /// publication. Reading drive status while holding this guard is supported.
    pub fn lock_mount_changes(&self) -> Result<MutexGuard<'_, ()>, String> {
        self.mount_changes.lock().map_err(|_| {
            "The Ultimate media session was interrupted. Reconnect before sending the command."
                .into()
        })
    }

    pub fn last_mount_mode(&self, disk: &DriveStatus) -> Option<MountMode> {
        let history = self.mount_history.lock().unwrap();
        let record = history[disk.drive as usize].as_ref()?;
        record.matches(disk).then_some(record.mode)
    }

    pub fn uploaded_disk_name(&self, disk: &DriveStatus) -> Option<String> {
        let history = self.mount_history.lock().unwrap();
        let record = history[disk.drive as usize].as_ref()?;
        (record.alias.is_some() && record.matches(disk)).then(|| record.source.clone())
    }

    pub fn eject(&self, drive: Drive) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        self.mount_history.lock().unwrap()[drive as usize] = None;
        self.put_machine_or_drive_command(&format!("drives/{}:remove", drive.id()), false)
            .map(|_| ())
    }

    /// Last acknowledged launch, which can differ from the hardware after external changes.
    pub fn temporary_cartridge(&self) -> Option<String> {
        TEMPORARY_CARTRIDGES.lock().unwrap().get(&self.base).cloned()
    }

    pub fn machine(&self, action: MachineAction) -> Result<MachineReply, String> {
        let _guard = self.lock_mount_changes()?;
        self.forget_sid_elapsed();
        if matches!(action, MachineAction::Reboot | MachineAction::PowerOff) {
            *self.mount_history.lock().unwrap() = Default::default();
        }
        let route = match action {
            MachineAction::Pause => "machine:pause",
            MachineAction::Resume => "machine:resume",
            MachineAction::Reset => "machine:reset",
            MachineAction::Reboot => "machine:reboot",
            MachineAction::PowerOff => "machine:poweroff",
            MachineAction::MenuButton => "machine:menu_button",
        };
        let reply = self.put_machine_or_drive_command(route, action == MachineAction::PowerOff)?;
        if matches!(action, MachineAction::Reboot | MachineAction::PowerOff) {
            TEMPORARY_CARTRIDGES.lock().unwrap().remove(&self.base);
        }
        if matches!(action, MachineAction::Reset | MachineAction::Reboot | MachineAction::PowerOff) {
            self.clear_sid();
        }
        Ok(reply)
    }

    fn put_machine_or_drive_command(
        &self,
        route: &str,
        power_off: bool,
    ) -> Result<MachineReply, String> {
        let mut request = self.headers(self.agent.put(format!("{}/{route}", self.base)));
        if power_off {
            let wait = Some(Duration::from_secs(5));
            request = request
                .config()
                .timeout_recv_response(wait)
                .timeout_recv_body(wait)
                .build();
        }
        match parse_response::<serde::de::IgnoredAny>(request.send_empty()) {
            Ok(_) => Ok(MachineReply::Accepted),
            Err(error) if power_off && error.kind == ReplyKind::Incomplete => {
                Ok(MachineReply::Unconfirmed)
            }
            Err(error) => Err(error.message),
        }
    }

    pub fn perform(&self, action: MediaAction, source: &MediaSource) -> Result<(), String> {
        self.perform_with_header(action, source, &[])
    }

    /// The REST API acknowledges launches but does not report the current SID.
    pub fn sid_loaded(&self) -> bool {
        self.sid_loaded.load(Ordering::Relaxed)
    }

    pub fn control_sid(&self, control: SidControl) -> Result<(), String> {
        let _guard = self.lock_mount_changes()?;
        if !self.sid_loaded() {
            return Err("No SID has been loaded on this connection.".into());
        }
        if matches!(control, SidControl::PauseResume | SidControl::FastForward) {
            self.forget_sid_elapsed();
        }
        let key = match control {
            SidControl::Previous => "minus",
            SidControl::PauseResume => {
                // A self-running RSID may never return to the player's keyboard scanner.
                // Freeze mode suspends and silences it, and the same button resumes it.
                let settings: serde_json::Value = self.get("configs/User%20Interface%20Settings/Interface%20Type")?;
                match settings.pointer("/User Interface Settings/Interface Type/current").and_then(|v| v.as_str()) {
                    Some("Freeze") => {
                        self.put_machine_or_drive_command("machine:menu_button", false)?;
                        return Ok(());
                    }
                    Some("Overlay on HDMI") => "space",
                    _ => return Err("The Ultimate did not report a supported menu interface type.".into()),
                }
            }
            SidControl::Next => "plus",
            SidControl::FastForward => "arrow_left",
            SidControl::Stop => {
                self.put_machine_or_drive_command("machine:reset", false)?;
                self.clear_sid();
                return Ok(());
            }
        };
        // While frozen these keystrokes go to the file browser or its settings.
        let request = self.agent.get(format!("{}/machine:menu_screen", self.base));
        let response = self.headers(request).call().map_err(|e| e.to_string())?;
        match response.status().as_u16() {
            200 => return Err("Close the Ultimate menu before sending SID player keys.".into()),
            404 => {} // Closed menu, or older firmware without menu_screen.
            _ => return read_response::<serde::de::IgnoredAny>(Ok(response)).map(|_| ()),
        }
        if matches!(control, SidControl::Next | SidControl::Previous) {
            return self.change_subtune(control, key);
        }
        keyboard::post(self, &[keyboard::KeyEvent::Tap(vec![key])]).map_err(|e| e.message)
    }

    /// Validate and extract a runnable program without contacting the Ultimate.
    /// Use a directory slot to disambiguate duplicate names, or None for the first PRG.
    fn disk_start_program(path: &Path, bytes: &[u8], slot: Option<usize>) -> Result<(String, Vec<u8>), String> {
        let format = crate::d64::DiskFormat::for_path(path).ok_or("Select a D64, D71 or D81 disk image.")?;
        let directory = format.directory(bytes)?;
        let entry = directory.entries.iter()
            .find(|e| e.runnable_prg() && slot.is_none_or(|s| s == e.slot))
            .ok_or("No readable PRG in this selection.")?;
        let program = format.extract_file(bytes, entry.slot)?;
        let load = usize::from(u16::from_le_bytes([program[0], program[1]]));
        if load + program.len() - 2 > 65536 {
            return Err("The PRG extends beyond C64 memory.".into());
        }
        Ok((entry.name.clone(), program))
    }

    /// Use a single immutable image for the mount and the DMA upload. Hold the
    /// media lock across both commands so another local request cannot swap disks.
    pub fn mount_and_run_disk(
        &self, drive: Drive, path: &Path, bytes: std::sync::Arc<[u8]>, slot: Option<usize>,
    ) -> Result<String, String> {
        let (name, program) = Self::disk_start_program(path, &bytes, slot)?;
        let _guard = self.lock_mount_changes()?;
        if !self.drives()?.iter().any(|d| d.drive == drive && d.enabled) {
            return Err("The selected Ultimate drive is disabled or unavailable.".into());
        }
        self.perform_media(
            MediaAction::Mount { drive, mode: MountMode::ReadOnly },
            &MediaSource::Memory { path: path.to_owned(), bytes },
        )?;
        self.run_disk_program(name, program)
    }

    fn run_disk_program(&self, name: String, program: Vec<u8>) -> Result<String, String> {
        self.perform_media(MediaAction::RunPrg, &MediaSource::Memory {
            path: "program.prg".into(), bytes: program.into(),
        }).map_err(|e| format!("Disk mounted, but could not run {name}: {e}"))?;
        self.clear_sid();
        Ok(name)
    }

    fn perform_media(&self, action: MediaAction, source: &MediaSource) -> Result<(), String> {
        self.perform_media_with_song(action, source, None)
    }

    fn perform_media_with_song(&self, action: MediaAction, source: &MediaSource, song: Option<u16>) -> Result<(), String> {
        self.perform_with_policy(action, source, song, false)?;
        if let MediaAction::Mount {drive,..} = action {
            self.remember_disk(drive, source);
        }
        Ok(())
    }

    fn perform_with_policy(&self, action: MediaAction, source: &MediaSource, song: Option<u16>, working_copy: bool) -> Result<(), String> {
        if matches!(action, MediaAction::Mount {mode: MountMode::ReadWrite,..}) {
            self.check_storage(true, working_copy)?;
        }
        let path = match source {
            MediaSource::TapecartGame(_) => Path::new("tapecart.prg"),
            MediaSource::Local(path) | MediaSource::Memory { path, .. } | MediaSource::FtpWrapped(path) => path.as_path(),
            MediaSource::Device(path) => Path::new(path),
        };
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut query = Vec::new();
        let number;
        if let Some(song) = song {
            number = song.to_string();
            query.push(("songnr", number.as_str()));
        }
        let route = match (action, MediaAction::for_path(path)) {
            (MediaAction::RunPrg, Some(MediaAction::RunPrg)) => "runners:run_prg".into(),
            (MediaAction::RunCrt, Some(MediaAction::RunCrt)) => "runners:run_crt".into(),
            (MediaAction::PlaySid, Some(MediaAction::PlaySid)) => "runners:sidplay".into(),
            (MediaAction::PlayMod, Some(MediaAction::PlayMod)) => "runners:modplay".into(),
            (MediaAction::Mount { drive, mode }, Some(MediaAction::Mount { .. })) => {
                if mode == MountMode::ReadWrite && matches!(source, MediaSource::Local(_) | MediaSource::Memory { .. }) {
                    return Err(
                        "Copy the image to device storage before mounting it read/write.".into(),
                    );
                }
                query.push(("type", extension.as_str()));
                query.push((
                    "mode",
                    match mode {
                        MountMode::ReadOnly => "readonly",
                        MountMode::ReadWrite => "readwrite",
                        MountMode::Temporary => "unlinked",
                    },
                ));
                format!("drives/{}:mount", drive.id())
            }
            _ => {
                return Err("This file type does not support the selected Ultimate action.".into());
            }
        };
        let url = format!("{}/{route}", self.base);
        if let MediaAction::Mount { drive, .. } = action {
            self.mount_history.lock().unwrap()[drive as usize] = None;
        }
        let response = match source {
            MediaSource::TapecartGame(game) => {
                if !crate::tapecart::is_game(game) { return Err("Select a Tapecart game.".into()); }
                let (bytes, _) = crate::archive::read(game, 65538, false, &Default::default()).map_err(|e| e.to_string())?;
                self.headers(self.agent.post(&url))
                .header("Content-Type", "application/octet-stream")
                .header("Content-Disposition", "attachment; filename=\"tapecart.prg\"")
                .send(bytes.as_slice())
            },
            MediaSource::Device(_) if extension == "p00" => return Err("Select the P00 in its connected Ultimate FTP pane.".into()),
            MediaSource::Device(_) if extension == "bin" => return Err("Select the BIN in its connected Ultimate FTP pane.".into()),
            MediaSource::Device(path) => {
                let key = if matches!(action, MediaAction::Mount { .. }) {
                    "image"
                } else {
                    "file"
                };
                self.headers(self.agent.put(&url))
                    .query_pairs(query)
                    .query(key, path)
                    .send_empty()
            }
            MediaSource::Local(path) | MediaSource::Memory { path, .. } | MediaSource::FtpWrapped(path) => {
                let request = self.headers(self.agent.post(&url)).query_pairs(query);
                // A basename is enough for firmware to label the uploaded file.
                let upload_path = match extension.as_str() {
                    "bin" => path.with_extension("crt"),
                    "p00" => path.with_extension("prg"),
                    _ => path.clone(),
                };
                let filename = upload_path
                    .file_name()
                    .ok_or("Select a media file.")?
                    .to_string_lossy()
                    .replace(
                        |c: char| c.is_control() || matches!(c, '"' | '\\' | '/'),
                        "_",
                    );
                let request = request
                    .header("Content-Type", "application/octet-stream")
                    .header(
                        "Content-Disposition",
                        format!("attachment; filename=\"{filename}\""),
                    );
                if extension == "p00" {
                    let data;
                    let bytes = if let MediaSource::Memory { bytes, .. } = source {
                        bytes.as_ref()
                    } else {
                        let (payload, total) = crate::xfer::read_limited(path, MAX_P00 + 1)
                            .map_err(|e| format!("Cannot read P00: {e}"))?;
                        if total != payload.len() as u64 {
                            return Err("Incomplete or oversized P00.".into());
                        }
                        data = payload;
                        &data
                    };
                    request.send(p00_program(bytes)?)
                } else if let MediaSource::Memory { bytes, .. } = source {
                    if extension == "bin" {
                        request.send(hucky::cartridge(bytes.as_ref())?.as_slice())
                    } else {
                        request.send(bytes.as_ref())
                    }
                } else if matches!(source, MediaSource::FtpWrapped(_)) {
                    if extension != "bin" { return Err("Expected a cartridge BIN.".into()); }
                    let (bytes, total) = crate::xfer::read_limited(path, hucky::MAX_ROM_BYTES + 1)
                        .map_err(|e| format!("Cannot read the BIN over FTP: {e}"))?;
                    if total != bytes.len() as u64 { return Err("Incomplete or oversized FTP BIN.".into()); }
                    request.send(hucky::cartridge(bytes.as_slice())?.as_slice())
                } else {
                    let mut file = std::fs::File::open(path)
                        .map_err(|e| format!("Cannot open the media file: {e}"))?;
                    if extension == "bin" {
                        request.send(hucky::cartridge(file)?.as_slice())
                    } else if action == MediaAction::RunCrt
                        && let Some(checkpoint) = freeze::upgrade_local_checkpoint(&mut file)?
                    {
                        request.send(checkpoint.as_slice())
                    } else {
                        request.send(file)
                    }
                }
            }
        };
        read_response::<serde::de::IgnoredAny>(response)?;
        if action == MediaAction::RunCrt {
            let mut name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if let MediaSource::Memory { bytes, .. } = source
                && bytes.starts_with(b"C64 CARTRIDGE   ")
                && let Some(header) = bytes.get(32..64)
                && let Ok(title) = std::str::from_utf8(header.split(|b| *b == 0).next().unwrap_or_default())
                && let Some(version) = title.trim().strip_prefix("MONKEY FREEZE ")
                && version.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
            {
                name = format!("Monkey Freeze {version}");
            }
            TEMPORARY_CARTRIDGES.lock().unwrap().insert(self.base.clone(), name);
        }
        if let MediaAction::Mount { drive, mode } = action {
            let image = match source {
                MediaSource::Device(image) => Some(image.clone()),
                MediaSource::Local(path) | MediaSource::Memory { path, .. } => path.file_name().and_then(|n| n.to_str()).map(str::to_owned),
                _ => None,
            };
            self.mount_history.lock().unwrap()[drive as usize] = image.map(|source_name| MountRecord {
                source: source_name,
                mode,
                pending_upload: matches!(source, MediaSource::Local(_) | MediaSource::Memory { .. })
                    .then(std::time::Instant::now),
                alias: None,
            });
        }
        Ok(())
    }
}

fn read_response<T: DeserializeOwned>(
    response: Result<Response<Body>, ureq::Error>,
) -> Result<T, String> {
    parse_response(response).map_err(|error| error.message)
}

struct ReplyError {
    message: String,
    kind: ReplyKind,
}

#[derive(PartialEq, Eq)]
enum ReplyKind {
    TransientRead,
    #[cfg(target_os = "linux")]
    ConnectTimeout,
    Other,
    Incomplete,
    Firmware { status: u16, errors: Vec<String> },
}

impl ReplyKind {
    fn from_interruption(interrupted: bool) -> Self {
        if interrupted {
            Self::Incomplete
        } else {
            Self::Other
        }
    }
}

impl From<String> for ReplyError {
    fn from(message: String) -> Self {
        Self {
            message,
            kind: ReplyKind::Other,
        }
    }
}

fn response_interrupted(error: &ureq::Error) -> bool {
    use std::io::ErrorKind;
    match error {
        ureq::Error::Io(e) => matches!(
            e.kind(),
            ErrorKind::UnexpectedEof
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
        ),
        ureq::Error::Timeout(ureq::Timeout::RecvResponse | ureq::Timeout::RecvBody) => true,
        _ => false,
    }
}

fn parse_response<T: DeserializeOwned>(
    response: Result<Response<Body>, ureq::Error>,
) -> Result<T, ReplyError> {
    parse_response_with(response, |e| ReplyKind::from_interruption(response_interrupted(e)))
}

// Only callers performing idempotent reads may opt into transport recovery.
fn parse_response_with<T: DeserializeOwned>(
    response: Result<Response<Body>, ureq::Error>,
    classify: fn(&ureq::Error) -> ReplyKind,
) -> Result<T, ReplyError> {
    let mut response = response.map_err(|e| ReplyError {
        message: format!("Ultimate HTTP request failed: {e}"),
        kind: classify(&e),
    })?;
    let status = response.status();
    let body = response
        .body_mut()
        .with_config()
        .limit(256 * 1024)
        .read_to_vec()
        .map_err(|e| ReplyError {
            message: format!("Cannot read Ultimate response (HTTP {status}): {e}"),
            kind: if status.is_success() { classify(&e) } else { ReplyKind::Other },
        })?;
    #[derive(Deserialize)]
    struct Reply {
        errors: Vec<String>,
        #[serde(flatten)]
        payload: serde_json::Value,
    }
    // A firmware operation can fail with HTTP 200. Read its errors before
    // decoding endpoint-specific fields, which can be missing on failure.
    let parse = serde_json::from_slice::<Reply>(&body);
    if let Ok(reply) = &parse
        && !reply.errors.is_empty()
    {
        return Err(ReplyError {
            message: format!("Ultimate (HTTP {status}): {}", reply.errors.join("; ")),
            kind: ReplyKind::Firmware {
                status: status.as_u16(),
                errors: reply.errors.clone(),
            },
        });
    }
    if matches!(status.as_u16(), 401 | 403) {
        return Err(format!("The Ultimate denied access (HTTP {status}).").into());
    }
    if !status.is_success() {
        return Err(format!("Ultimate returned HTTP {status}.").into());
    }
    let reply = parse.map_err(|e| ReplyError {
        message: format!("Invalid Ultimate response: {e}"),
        kind: ReplyKind::from_interruption(e.is_eof()),
    })?;
    serde_json::from_value(reply.payload)
        .map_err(|e| format!("Invalid Ultimate response: {e}").into())
}

#[cfg(test)]
mod tests;
