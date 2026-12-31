//! Live REU transfers. Only the independent remote terminal receives keystrokes.
//! No local menu, machine input, pause, configuration write or reset fallback.
mod dma;
mod settings;
#[cfg(target_os = "linux")]
mod smb;
mod terminal;
use super::{UltimateClient, configuration::Snapshot};
use crate::{ftp::Remote, safe_write};
pub(super) use dma::load_checkpoint_locked;
pub use dma::{Image, clear_verified, load_verified};
use monkey_commander_domain::remote::Site;
use regex::Regex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::Path,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};
use terminal::{Expected, FIELD, TEMP_ROW, TITLE, Terminal, echo_complete};

type Result<T> = std::result::Result<T, String>;
const DOWN: &str = "\x1b[B";
const RIGHT: &str = "\x1b[C";
const ACTIONS: &str = "\x1b[11~";
const SAVE: &str = "Save REU Memory";
const UNEXPECTED: &str = "Unexpected Ultimate remote menu. Export stopped.";
const TEMP: &str = "/Temp";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteStep {
    Backup,
    Dma,
    Verify,
}

pub const RESTORING_MACHINE: &str = "Restoring machine and expansion registers…";

pub enum Update {
    Diagnostic(String),
    Step(WriteStep),
    Stage(String),
    Bytes { done: u64, total: u64 },
    Backup(Arc<Image>),
}

pub struct Monitor<'a> {
    pub cancelled: Arc<AtomicBool>,
    pub report: &'a dyn Fn(Update),
}

impl Default for Monitor<'static> {
    fn default() -> Self {
        Self {
            cancelled: Arc::default(),
            report: &|_| {},
        }
    }
}

impl Monitor<'_> {
    pub(super) fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err("Expansion transfer cancelled.".into())
        } else {
            Ok(())
        }
    }

    fn step(&self, step: WriteStep) -> Result<()> {
        (self.report)(Update::Step(step));
        self.check()
    }

    pub(super) fn diagnostic(&self, detail: String) {
        (self.report)(Update::Diagnostic(detail));
    }

    pub(super) fn stage(&self, text: impl Into<String>) {
        (self.report)(Update::Stage(text.into()));
    }

    fn bytes(&self, done: u64, total: u64) {
        (self.report)(Update::Bytes { done, total });
    }

    fn copy(&self, mut reader: impl Read, mut out: impl Write, size: u64) -> io::Result<()> {
        let mut buf = [0u8; 32768];
        let mut done = 0;
        self.bytes(0, size);
        loop {
            self.check().map_err(io::Error::other)?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            let next = done + n as u64;
            if next > size {
                return Err(io::Error::other(
                    "Expansion image exceeds the expected size.",
                ));
            }
            out.write_all(&buf[..n])?;
            if next * 100 / size > done * 100 / size {
                self.bytes(next, size);
            }
            done = next;
        }
        if done != size {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                format!("Expected {size} expansion bytes, received {done}."),
            ));
        }
        self.check().map_err(io::Error::other)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Disabled,
    Reu,
    GeoRam,
}

fn field<'a>(snapshot: &'a Snapshot, key: &str) -> Result<&'a str> {
    let mut values = ["REU Settings", "C64 and Cartridge Settings"]
        .into_iter()
        .filter_map(|cat| snapshot.settings.get(cat)?.get(key));
    let first = values.next().ok_or_else(|| format!("Missing {key}."))?;
    if values.any(|v| v != first) {
        return Err(format!("Conflicting {key} settings."));
    }
    first.as_str().ok_or_else(|| format!("Invalid {key}."))
}

pub fn mode(snapshot: &Snapshot) -> Result<Mode> {
    match field(snapshot, "RAM Expansion Unit")? {
        "Enabled" => Ok(Mode::Reu),
        "Disabled" => Ok(Mode::Disabled),
        "GeoRAM Mode" => Ok(Mode::GeoRam),
        _ => Err("Unknown expansion mode.".into()),
    }
}

/// Both formats address the same bytes. When disabled either format can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupFormat {
    Reu,
    GeoRam,
}

impl BackupFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Reu => "reu",
            Self::GeoRam => "georam",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Reu => "REU",
            Self::GeoRam => "GeoRAM",
        }
    }
}

impl Mode {
    pub fn accepts_remote(self, path: &str) -> bool {
        self.extension(Path::new(path))
            .is_ok_and(|ext| super::configuration::valid_expansion_image(path, ext))
    }

    fn extension(self, path: &Path) -> Result<&'static str> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        match self {
            Mode::GeoRam | Mode::Disabled if ext.eq_ignore_ascii_case("georam") => Ok("georam"),
            Mode::Reu | Mode::Disabled if ext.eq_ignore_ascii_case("reu") => Ok("reu"),
            Mode::GeoRam => Err("Choose a .georam filename.".into()),
            Mode::Reu => Err("Choose a .reu filename.".into()),
            Mode::Disabled => Err("Choose a .reu or .georam filename.".into()),
        }
    }
}

fn export_extension(snapshot: &Snapshot, path: &Path) -> Result<&'static str> {
    mode(snapshot)?.extension(path)
}

pub fn capacity(snapshot: &Snapshot) -> Result<u64> {
    mode(snapshot)?;
    let bytes = field(snapshot, "REU Size")?
        .split_once(' ')
        .and_then(|(n, unit)| {
            n.parse::<u64>().ok()?.checked_mul(match unit {
                "KB" => 1024,
                "MB" => 1024 * 1024,
                _ => return None,
            })
        })
        .ok_or("Unknown REU size.")?;
    if !bytes.is_power_of_two() || !(128 * 1024..=16 * 1024 * 1024).contains(&bytes) {
        return Err("Unsupported REU size.".into());
    }
    Ok(bytes)
}

// Transport retries are local to each read phase. All other errors stop.
fn transport(kind: io::ErrorKind) -> bool {
    use io::ErrorKind::*;
    matches!(
        kind,
        TimedOut
            | WouldBlock
            | ConnectionAborted
            | ConnectionReset
            | ConnectionRefused
            | NotConnected
            | BrokenPipe
            | UnexpectedEof
    )
}

#[derive(Debug)]
enum CaptureError {
    Transient(String),
    Stop(String),
}
type Capture<T> = std::result::Result<T, CaptureError>;
impl From<String> for CaptureError {
    fn from(s: String) -> Self {
        Self::Stop(s)
    }
}
impl From<&str> for CaptureError {
    fn from(s: &str) -> Self {
        Self::Stop(s.into())
    }
}
impl From<CaptureError> for String {
    fn from(e: CaptureError) -> Self {
        match e {
            CaptureError::Transient(s) | CaptureError::Stop(s) => s,
        }
    }
}
impl CaptureError {
    fn network(e: io::Error) -> Self {
        if transport(e.kind()) {
            Self::Transient(e.to_string())
        } else {
            Self::Stop(e.to_string())
        }
    }

    fn context(self, detail: &str) -> Self {
        match self {
            Self::Transient(s) => Self::Transient(format!("{s} {detail}")),
            Self::Stop(s) => Self::Stop(format!("{s} {detail}")),
        }
    }
}

// A menu repaint encodes the selected row with bright white, other rows dim.
// Reject duplicate, stale or unrecognised highlights rather than counting keys.
fn highlight(update: &str, root: bool) -> Result<Option<String>> {
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\x1b\[(\d+);(\d+)H((?:\x1b(?:\[[0-9;]*m|\(B))*)([ -~]+)").unwrap()
    });
    let mut choices = ROW.captures_iter(update).filter_map(|c| {
        let style = &c[3];
        if !style.contains("\x1b[0;37;1m") || !style.contains("\x1b[27m") {
            return None;
        }
        if root && &c[2] != "2" {
            return None;
        }
        let label = c[4].trim();
        (!label.is_empty()).then(|| label.to_owned())
    });
    let one = choices.next();
    if choices.next().is_some() {
        return Err(UNEXPECTED.into());
    }
    Ok(one)
}

fn selection(update: &str, root: bool) -> Result<String> {
    highlight(update, root)?.ok_or_else(|| UNEXPECTED.into())
}

fn prompt(
    exchange: &mut impl FnMut(&str, Expected<'_>) -> Capture<String>,
    suffix: &str,
) -> Capture<()> {
    let root = exchange("", Expected::Browser)?;
    if !root.contains("*** C64 Ultimate ")
        || !root.contains("*** Remote ***")
        || !root.contains("F7=Help")
    {
        return Err("Expected the C64 Ultimate remote browser with F1 actions. Check firmware and Telnet access.".into());
    }
    let mut current = selection(&root, true)?;
    for _ in 0..16 {
        if current.split_whitespace().eq(["Temp", "RAM", "Disk"]) {
            break;
        }
        current = selection(&exchange(DOWN, Expected::RootRow)?, true)?;
    }
    if !current.split_whitespace().eq(["Temp", "RAM", "Disk"])
        || !exchange(RIGHT, Expected::Temp)?.contains(TEMP_ROW)
    {
        return Err("Cannot confirm the Ultimate /Temp folder.".into());
    }
    if selection(&exchange(ACTIONS, Expected::Row("Create"))?, false)? != "Create"
        || selection(&exchange(DOWN, Expected::Row("Power & Reset"))?, false)? != "Power & Reset"
    {
        return Err(UNEXPECTED.into());
    }
    let submenu = exchange(RIGHT, Expected::Submenu)?;
    if !submenu.contains(SAVE) || selection(&submenu, false)? != "Reset C64" {
        return Err(UNEXPECTED.into());
    }
    for expected in [
        "Reboot C64",
        "Reboot (Clr Mem)",
        "Power OFF",
        "Power Cycle",
        "Save C64 Memory",
        SAVE,
    ] {
        if selection(&exchange(DOWN, Expected::Row(expected))?, false)? != expected {
            return Err(UNEXPECTED.into());
        }
    }
    let dialog = exchange("\r", Expected::Filename)?;
    if !dialog.contains(TITLE) || !dialog.ends_with(FIELD) {
        return Err("Unexpected REU filename prompt.".into());
    }
    let echo = exchange(suffix, Expected::Echo(suffix))?;
    if !echo_complete(&echo, suffix)? {
        return Err("Incomplete filename echo.".into());
    }
    Ok(())
}

fn active(file: &Remote, client: &Arc<UltimateClient>) -> Result<()> {
    if !file
        .current_ultimate()
        .is_some_and(|c| Arc::ptr_eq(&c, client))
    {
        return Err("The Ultimate FTP connection changed.".into());
    }
    Ok(())
}

fn download(
    reader: impl Read,
    path: &Path,
    size: u64,
    replace: bool,
    monitor: &Monitor<'_>,
    validate: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    crate::safety::check_file(path, replace).map_err(io::Error::other)?;
    let before_commit = || {
        monitor.check().map_err(io::Error::other)?;
        validate()?;
        monitor.check().map_err(io::Error::other)
    };
    #[cfg(target_os = "linux")]
    if crate::fsops::linux_smb::on_share(path) {
        // The capture is bounded by the configured capacity (at most 16 MiB).
        // Keep FTP read retries separate from writes to the share.
        let mut bytes = Vec::with_capacity(size as usize);
        monitor.copy(reader, &mut bytes, size)?;
        return smb::save(path, replace, &bytes, monitor, before_commit);
    }
    safe_write::write_staged_checked(
        path,
        replace,
        |out, _| {
            monitor.copy(reader, &mut *out, size)?;
            out.sync_all()
        },
        before_commit,
    )
}

pub fn export(
    client: &Arc<UltimateClient>,
    site: &Site,
    expected: &Snapshot,
    path: &Path,
    replace: bool,
    monitor: &Monitor<'_>,
) -> Result<String> {
    monitor.check()?;
    let _guard = client.lock_mount_changes()?;
    crate::safety::check_file(path, replace)?;
    client.check_storage(false, true)?;
    let phase = match (export_extension(expected, path)?, mode(expected)?) {
        ("georam", Mode::Disabled) => "Save shared memory (expansion disabled)",
        ("georam", _) => "Save GeoRAM",
        _ => "Save REU",
    };
    let warning = export_locked(
        client,
        site,
        expected,
        path,
        Purpose::Save { replace },
        monitor,
        phase,
    )?;
    Ok(format!(
        "{phase} · Saved {} bytes to {}{warning}",
        capacity(expected)?,
        path.display()
    ))
}

// This boundary owns only reads. Never pass a save, a delete or a DMA operation.
fn retry_reads(
    monitor: &Monitor<'_>,
    label: &str,
    mut read: impl FnMut() -> Capture<()>,
) -> Result<()> {
    for attempt in 1..=3 {
        monitor.check()?;
        let start = Instant::now();
        match read() {
            Ok(()) => {
                if attempt > 1 {
                    monitor.diagnostic(format!("{label} recovered on attempt {attempt}."));
                }
                return Ok(());
            }
            Err(CaptureError::Stop(e)) => return Err(e),
            Err(CaptureError::Transient(e)) => {
                monitor.diagnostic(format!(
                    "{label} interrupted on attempt {attempt} after {} ms.",
                    start.elapsed().as_millis()
                ));
                if attempt == 3 {
                    return Err(e);
                }
                monitor.stage(format!("{label} · Retrying read {} of 3…", attempt + 1));
                for _ in 0..5 * attempt {
                    monitor.check()?;
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
    unreachable!()
}

pub(super) fn check_settings(
    client: &Arc<UltimateClient>,
    expected: &Snapshot,
    monitor: &Monitor<'_>,
) -> Result<()> {
    retry_reads(monitor, "Expansion settings", || {
        settings::check(client, expected, monitor)
    })
}

fn same_image(stat: Option<crate::net::Stat>, original: &crate::net::Stat) -> Result<()> {
    if !stat.is_some_and(|s| {
        !s.is_dir && !s.is_link && s.len == original.len && s.modified == original.modified
    }) {
        return Err("Temporary image missing or changed.".into());
    }
    Ok(())
}

pub(super) fn capture_checkpoint_locked(
    client: &Arc<UltimateClient>,
    site: &Site,
    expected: &Snapshot,
    monitor: &Monitor<'_>,
) -> Result<Vec<u8>> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join(match mode(expected)? {
        Mode::Reu => "checkpoint.reu",
        Mode::GeoRam => "checkpoint.georam",
        Mode::Disabled => return Err("Expansion disabled.".into()),
    });
    let note = export_locked(
        client,
        site,
        expected,
        &path,
        Purpose::Save { replace: false },
        monitor,
        "Checkpoint",
    )?;
    if !note.is_empty() {
        return Err(note);
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

enum Purpose<'a> {
    Save { replace: bool },
    Verify(&'a [u8]),
}

// Keep the same device lock across backup, DMA and the independent readback.
fn export_locked(
    client: &Arc<UltimateClient>,
    site: &Site,
    expected: &Snapshot,
    path: &Path,
    purpose: Purpose<'_>,
    monitor: &Monitor<'_>,
    phase: &str,
) -> Capture<String> {
    export_extension(expected, path)?;
    monitor.check()?;
    client.check_storage(false, true)?;
    monitor.stage(format!("{phase} · Checking settings…"));
    safe_write::check_target(path).map_err(|e| e.to_string())?;
    let size = capacity(expected)?;
    check_settings(client, expected, monitor)?;
    let suffix = format!(
        "{:012}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
            % 1_000_000_000_000
    );
    // The firmware always names its raw /Temp image .reu, including GeoRAM exports.
    let name = format!("memory{suffix}.reu");
    let file = Remote::open(site.clone(), TEMP.into())
        .map_err(|e| e.to_string())?
        .child(&name);
    active(&file, client)?;
    let unused = || -> Capture<()> {
        if file.entry().map_err(CaptureError::network)?.is_some() {
            return Err("Temporary REU filename already exists. Retry.".into());
        }
        Ok(())
    };
    unused()?;
    monitor.check()?;
    monitor.stage(format!(
        "{phase} · Finding Save REU Memory in the remote menu…"
    ));
    let mut term = Terminal::connect(site)?;
    prompt(
        &mut |key, expected| term.exchange(key, expected, monitor),
        &suffix,
    )?;
    active(&file, client)?;
    unused()?;
    monitor.stage(format!("{phase} · Saving to the Ultimate RAM disk…"));
    monitor.check()?;
    // Once submitted, wait for the confirmed file before honouring cancellation.
    // Until firmware success and file ownership are confirmed, an interrupted
    // submission has an unknown outcome. Surface its path instead of retrying.
    let mut transfer = || -> Result<crate::net::Stat> {
        term.0.write_all(b"\r").map_err(|e| e.to_string())?;
        let done = term.receive(Expected::Saved(size), monitor)?;
        if !done.contains(&format!("Bytes saved: {size} ")) {
            return Err("The Ultimate did not report the expected REU byte count.".into());
        }
        // Acknowledge only the explicit success dialog so firmware can close the file.
        term.0.write_all(b"\r").map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(300));
        active(&file, client)?;
        let stat = file
            .entry()
            .map_err(|e| e.to_string())?
            .ok_or("No REU image appeared on FTP.")?;
        if stat.is_dir || stat.is_link || stat.len != size {
            return Err("Unexpected REU file type or length.".into());
        }
        Ok(stat)
    };
    let original = transfer().map_err(|e| format!("{e} Check /Temp/{name} on the Ultimate."))?;
    drop(term);
    let label = format!("{phase} · /Temp/{name}");
    monitor.diagnostic(format!("{label} confirmed ({size} bytes)."));
    // Once the firmware has committed this capture, retries can only read this
    // same path. Never propagate Transient to the outer menu retry loop.
    let downloaded = retry_reads(monitor, &label, || {
        monitor.stage(format!("{phase} · Checking settings before download…"));
        settings::check(client, expected, monitor)?;
        active(&file, client)?;
        same_image(file.entry().map_err(CaptureError::network)?, &original)?;
        monitor.check()?;
        monitor.stage(format!("{phase} · Downloading through FTP…"));
        download(
            file.reader().map_err(CaptureError::network)?,
            path,
            size,
            matches!(purpose, Purpose::Save { replace: true }),
            monitor,
            || {
                active(&file, client).map_err(io::Error::other)?;
                same_image(file.entry()?, &original).map_err(io::Error::other)
            },
        )
        .map_err(CaptureError::network)
    });
    if let Err(reason) = &downloaded
        && monitor.check().is_ok()
    {
        return Err(format!("{reason} Check /Temp/{name} on the Ultimate.").into());
    }
    // A mismatch is conclusive. Compare once, outside all download retries,
    // while the confirmed capture is still available for inspection.
    if downloaded.is_ok()
        && let Purpose::Verify(wanted) = purpose
    {
        monitor.stage("Comparing the full expansion image with the expected contents…");
        std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|actual| dma::compare(wanted, &actual))
            .map_err(|e| format!("{e} Check /Temp/{name} on the Ultimate."))?;
        monitor.diagnostic(format!("{label} matched all {size} bytes."));
    }
    monitor.stage(format!("{phase} · Removing the temporary image…"));
    let mut message = String::new();
    let cleanup = || -> Result<()> {
        active(&file, client)?;
        same_image(file.entry().map_err(|e| e.to_string())?, &original)?;
        file.unlink_once().map_err(|e| e.to_string())?;
        if file.entry().map_err(|e| e.to_string())?.is_some() {
            return Err("Temporary image still present".into());
        }
        Ok(())
    };
    if let Err(e) = cleanup() {
        message.push_str(&format!(". Check /Temp/{name} for cleanup: {e}"));
    }
    monitor.diagnostic(if message.is_empty() {
        format!("{label} removed.")
    } else {
        format!("{label} cleanup unconfirmed.")
    });
    if let Err(e) = downloaded {
        return Err(format!("{e}{message}").into());
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(text: &str) -> String {
        format!("\x1b[4;2H\x1b[0;37;1m\x1b[27m{text}   ")
    }

    fn screens() -> Vec<String> {
        vec![
            format!(
                "*** C64 Ultimate (V1.50) 1.2.1 *** Remote *** F7=Help{}",
                lit("SD   SD Card")
            ),
            lit("Temp    RAM Disk"),
            "\x1b[24;1H/Temp/  ".into(),
            lit("Create"),
            lit("Power & Reset"),
            format!(
                "{}\x1b[14;28H\x1b[27m\x1b[0;31;2mSave REU Memory ",
                lit("Reset C64")
            ),
            lit("Reboot C64"),
            lit("Reboot (Clr Mem)"),
            lit("Power OFF"),
            lit("Power Cycle"),
            lit("Save C64 Memory"),
            lit(SAVE),
            "Save REU memory as..\x1b[13;19Hmemory\x1b[13;25H".into(),
            "1   \x1b[13;26H2  \x1b[13;27H".into(),
        ]
    }

    #[test]
    fn georam_export_modes_and_conflicting_settings() {
        let cat = "C64 and Cartridge Settings";
        let mut snapshot:Snapshot=serde_json::from_value(serde_json::json!({
          "version":1,"product":"C64 Ultimate","firmware":"1.2.1","created":"","name":"","description":"",
          "settings":{(cat):{"RAM Expansion Unit":"GeoRAM Mode","REU Size":"128 KB"}}
        })).unwrap();
        let geo = Path::new("disk.GEORAM");
        let reu = Path::new("memory.reu");
        assert_eq!(capacity(&snapshot).unwrap(), 131072);
        assert!(export_extension(&snapshot, geo).is_ok());
        assert!(export_extension(&snapshot, reu).is_err());
        snapshot
            .settings
            .get_mut(cat)
            .unwrap()
            .insert("RAM Expansion Unit".into(), "Disabled".into());
        assert!(export_extension(&snapshot, geo).is_ok());
        assert!(export_extension(&snapshot, reu).is_ok());
        snapshot
            .settings
            .get_mut(cat)
            .unwrap()
            .insert("RAM Expansion Unit".into(), "Enabled".into());
        assert!(export_extension(&snapshot, geo).is_err());
        assert!(export_extension(&snapshot, reu).is_ok());
        snapshot
            .settings
            .entry("REU Settings".into())
            .or_default()
            .insert("RAM Expansion Unit".into(), "GeoRAM Mode".into());
        assert!(capacity(&snapshot).is_err());
    }

    #[test]
    fn reu_remote_only_activates_the_confirmed_save_row() {
        let mut data = screens().into_iter();
        let mut keys = vec![];
        prompt(
            &mut |key, _| {
                keys.push(key.to_string());
                Ok(data.next().unwrap())
            },
            "12",
        )
        .unwrap();
        assert_eq!(
            keys,
            [
                "", DOWN, RIGHT, ACTIONS, DOWN, RIGHT, DOWN, DOWN, DOWN, DOWN, DOWN, DOWN, "\r",
                "12"
            ]
        );
        for i in 0..12 {
            let mut data = screens();
            data[i] = lit("Power OFF") + &lit(SAVE);
            let mut iter = data.into_iter();
            let result = prompt(
                &mut |key, _| {
                    assert_ne!(key, "\r", "submitted on unexpected screen {i}");
                    Ok(iter.next().unwrap())
                },
                "12",
            );
            assert!(result.is_err());
        }
    }

    #[test]
    fn reu_never_confirms_overwrite_or_an_unexpected_filename() {
        for (index, unexpected) in [(12, "Overwrite?"), (13, "9   \x1b[13;26H2   \x1b[13;27H")] {
            let mut data = screens();
            data[index] = unexpected.into();
            let mut iter = data.into_iter();
            assert!(prompt(&mut |_, _| Ok(iter.next().unwrap()), "12").is_err());
        }
    }

    #[test]
    fn reu_cancelled_download_preserves_target_and_removes_stage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keep.reu");
        std::fs::write(&path, b"before").unwrap();
        for stop in [0, 32768, 65536] {
            let flag = Arc::new(AtomicBool::new(false));
            let monitor = Monitor {
                cancelled: flag.clone(),
                report: &|update| {
                    if matches!(update,Update::Bytes{done,..} if done == stop) {
                        flag.store(true, Ordering::Relaxed);
                    }
                },
            };
            let error =
                download(&vec![1; 65536][..], &path, 65536, true, &monitor, || Ok(())).unwrap_err();
            assert!(error.to_string().contains("cancelled"));
            assert_eq!(std::fs::read(&path).unwrap(), b"before");
            assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        }
    }

    #[test]
    fn changed_ftp_image_stops_before_publication() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("previous.georam");
        std::fs::write(&path, b"original").unwrap();
        let result = download(
            &b"captured"[..],
            &path,
            8,
            true,
            &Monitor::default(),
            || Err(io::Error::other("Temporary image changed")),
        );
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    fn reu_staging_preserves_previous_image_on_bad_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.reu");
        std::fs::write(&path, b"before").unwrap();
        for n in [0, 127, 129] {
            assert!(
                download(
                    &vec![1; n][..],
                    &path,
                    128,
                    true,
                    &Monitor::default(),
                    || Ok(())
                )
                .is_err()
            );
            assert_eq!(std::fs::read(&path).unwrap(), b"before");
        }
        assert!(
            download(
                &[1u8; 128][..],
                &path,
                128,
                false,
                &Monitor::default(),
                || Ok(())
            )
            .is_err()
        );
        download(
            &[2u8; 128][..],
            &path,
            128,
            true,
            &Monitor::default(),
            || Ok(()),
        )
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [2; 128]);
    }
}
