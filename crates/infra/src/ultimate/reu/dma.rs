//! The port 64 REUWRITE command is write-only. Verify through the separate
//! remote-menu export rather than treating TCP delivery as proof of a write.
use super::*;
use std::fs::{self, File};

// Keep the in-flight command short even on a congested Live View connection.
#[cfg(target_os = "linux")]
const CHUNK: usize = 8 * 1024;
#[cfg(not(target_os = "linux"))]
const CHUNK: usize = 32 * 1024;
const LIMIT: usize = 1 << 24;

/// Hold exactly the bytes reviewed by the user, even if the source changes.
pub struct Image {
    source: String,
    extension: &'static str,
    bytes: Vec<u8>,
}

impl Image {
    pub fn local(path: &Path, expected: &Snapshot, monitor: &Monitor<'_>) -> Result<Self> {
        let extension = mode(expected)?.extension(path)?;
        let f = File::open(path).map_err(|e| e.to_string())?;
        let meta = f.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err("Select a regular expansion image.".into());
        }
        Self::read(
            path.display().to_string(),
            f,
            meta.len(),
            capacity(expected)?,
            extension,
            monitor,
        )
    }

    pub fn ultimate(
        client: &Arc<UltimateClient>,
        site: &Site,
        path: &str,
        expected: &Snapshot,
        monitor: &Monitor<'_>,
    ) -> Result<Self> {
        monitor.check()?;
        if !mode(expected)?.accepts_remote(path) {
            return Err("Invalid Ultimate expansion image path.".into());
        }
        let extension = mode(expected)?.extension(Path::new(path))?;
        let file = Remote::open(site.clone(), path.into()).map_err(|e| e.to_string())?;
        active(&file, client)?;
        let stat = file
            .entry()
            .map_err(|e| e.to_string())?
            .ok_or("Expansion image not found.")?;
        if stat.is_link || stat.is_dir {
            return Err("Select a regular expansion image.".into());
        }
        Self::read(
            format!("{} {path}", site.host),
            file.reader().map_err(|e| e.to_string())?,
            stat.len,
            capacity(expected)?,
            extension,
            monitor,
        )
    }

    fn read(
        source: String,
        reader: impl Read,
        len: u64,
        size: u64,
        extension: &'static str,
        monitor: &Monitor<'_>,
    ) -> Result<Self> {
        if len == 0 || len > size || len > LIMIT as u64 {
            return Err(format!(
                "Image is {len} bytes. Select a nonempty image up to {size} bytes."
            ));
        }
        let mut bytes = Vec::with_capacity(len as usize);
        monitor.stage("Reading the expansion image…");
        monitor
            .copy(reader, &mut bytes, len)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            source,
            bytes,
            extension,
        })
    }

    pub fn can_restore(&self, mode: Mode, size: u64) -> bool {
        self.byte_count() as u64 == size && WritePlan::Load(self).format(mode).is_ok()
    }

    pub fn is_georam(&self) -> bool {
        self.extension == "georam"
    }

    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn byte_count(&self) -> usize {
        self.bytes.len()
    }
}

fn identify(stream: &mut TcpStream, firmware: &str) -> Result<()> {
    stream
        .write_all(&[0x0e, 0xff, 0, 0])
        .map_err(|e| e.to_string())?;
    let mut len = [0];
    stream
        .read_exact(&mut len)
        .map_err(|_| "Ultimate DMA identification failed.")?;
    let mut title = vec![0; len[0] as usize];
    stream.read_exact(&mut title).map_err(|e| e.to_string())?;
    let title = String::from_utf8_lossy(&title);
    if !title.starts_with("*** C64 Ultimate ")
        || !title.split_whitespace().any(|word| word == firmware)
    {
        return Err("DMA service did not identify the expected C64 Ultimate firmware.".into());
    }
    Ok(())
}

fn connect(site: &Site, firmware: &str) -> Result<TcpStream> {
    let timeout = Duration::from_secs(8);
    let mut stream = (site.host.as_str(), 64)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())
        .ok_or("Cannot connect to Ultimate DMA Service on TCP port 64.")?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    identify(&mut stream, firmware)?;
    Ok(stream)
}

fn write_frames(
    bytes: &[u8],
    monitor: &Monitor<'_>,
    mut send: impl FnMut(&[u8]) -> Result<()>,
) -> Result<usize> {
    if bytes.is_empty() || bytes.len() > LIMIT {
        return Err("Invalid DMA length.".into());
    }
    let mut packet = Vec::with_capacity(CHUNK + 7);
    monitor.bytes(0, bytes.len() as u64);
    for (index, chunk) in bytes.chunks(CHUNK).enumerate() {
        let offset = index * CHUNK;
        if monitor.check().is_err() {
            return Ok(offset);
        }
        packet.clear();
        packet.extend_from_slice(&0xff07u16.to_le_bytes());
        // Length includes the three little-endian address bytes.
        packet.extend_from_slice(&((chunk.len() + 3) as u16).to_le_bytes());
        packet.extend_from_slice(&(offset as u32).to_le_bytes()[..3]);
        packet.extend_from_slice(chunk);
        send(&packet).map_err(|e| format!("DMA failed at expansion offset {offset}: {e}"))?;
        monitor.bytes((offset + chunk.len()) as u64, bytes.len() as u64);
    }
    Ok(bytes.len())
}

#[cfg(any(test, not(target_os = "linux")))]
fn write_image(out: &mut impl Write, bytes: &[u8], monitor: &Monitor<'_>) -> Result<usize> {
    write_frames(bytes, monitor, |packet| {
        out.write_all(packet).map_err(|e| e.to_string())
    })
}

#[cfg(not(target_os = "linux"))]
fn send_dma(
    mut stream: TcpStream,
    firmware: &str,
    bytes: &[u8],
    monitor: &Monitor<'_>,
) -> Result<usize> {
    let sent = write_image(&mut stream, bytes, monitor)?;
    monitor.stage(format!(
        "Waiting for the Ultimate after sending {sent} of {} bytes…",
        bytes.len()
    ));
    identify(&mut stream, firmware)?;
    Ok(sent)
}

#[cfg(target_os = "linux")]
fn send_dma(
    stream: TcpStream,
    firmware: &str,
    bytes: &[u8],
    monitor: &Monitor<'_>,
) -> Result<usize> {
    // The initial identification keeps its short timeout. A reply behind a slow
    // write needs more time, even if the user cancelled during that command.
    send_ordered(stream, firmware, bytes, monitor, Duration::from_secs(30))
}

#[cfg(target_os = "linux")]
fn send_ordered(
    mut stream: TcpStream,
    firmware: &str,
    bytes: &[u8],
    monitor: &Monitor<'_>,
    timeout: Duration,
) -> Result<usize> {
    use socket2::SockRef;

    // A successful write_all only enqueues bytes. Without a reply between
    // commands, the final query can time out behind a large Linux send queue.
    // If a command fails, discard unsent data on close instead of leaving TCP
    // to transmit in the background after the transfer lock is released.
    stream
        .set_nodelay(true)
        .and_then(|()| stream.set_read_timeout(Some(timeout)))
        .and_then(|()| SockRef::from(&stream).set_linger(Some(Duration::ZERO)))
        .map_err(|e| format!("Cannot prepare the DMA connection: {e}"))?;
    let start = Instant::now();
    let mut slowest = Duration::ZERO;
    let mut acknowledged = 0;
    let result = write_frames(bytes, monitor, |packet| {
        let frame = Instant::now();
        stream.write_all(packet).map_err(|e| e.to_string())?;
        // IDENTIFY is ordered on this connection. It bounds the outstanding
        // writes but cannot replace the independent full FTP comparison.
        identify(&mut stream, firmware)?;
        slowest = slowest.max(frame.elapsed());
        acknowledged += packet.len() - 7;
        Ok(())
    });
    monitor.diagnostic(format!(
        "DMA · Ordered replies for {acknowledged} of {} bytes in {} ms. Longest completed command {} ms.",
        bytes.len(), start.elapsed().as_millis(), slowest.as_millis()
    ));
    let sent = result.map_err(|error| {
        format!("{error} The last DMA command is unconfirmed. Keep the C64 idle and check that memory is stable before restoring.")
    })?;
    // All submitted commands received replies, including on normal cancellation.
    SockRef::from(&stream)
        .set_linger(None)
        .map_err(|e| format!("Cannot finish the DMA connection: {e}"))?;
    Ok(sent)
}

pub(super) fn compare(expected: &[u8], actual: &[u8]) -> Result<()> {
    if expected.len() != actual.len() {
        return Err("Expansion readback length changed.".into());
    }
    if let Some(offset) = expected.iter().zip(actual).position(|(a, b)| a != b) {
        return Err(format!(
            "Verification failed at expansion address ${offset:06X}. Running software may have changed memory."
        ));
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum WritePlan<'a> {
    Load(&'a Image),
    Clear(BackupFormat),
}

impl WritePlan<'_> {
    fn format(self, mode: Mode) -> Result<BackupFormat> {
        let format = match self {
            Self::Clear(format) => format,
            Self::Load(image) if image.is_georam() => BackupFormat::GeoRam,
            Self::Load(_) => BackupFormat::Reu,
        };
        match (mode, format) {
            (Mode::GeoRam, BackupFormat::Reu) | (Mode::Reu, BackupFormat::GeoRam) => {
                Err("Image format does not match the expansion mode.".into())
            }
            _ => Ok(format),
        }
    }

    // Transform the in-memory copy only. The recovery file remains untouched.
    fn prepare(self, expected: &mut [u8]) -> Result<usize> {
        match self {
            Self::Clear(_) => {
                expected.fill(0);
                Ok(expected.len())
            }
            Self::Load(image) => {
                let end = image.byte_count();
                expected
                    .get_mut(..end)
                    .ok_or("Image exceeds the configured expansion capacity.")?
                    .copy_from_slice(&image.bytes);
                Ok(end)
            }
        }
    }
}

pub fn clear_verified(
    client: &Arc<UltimateClient>,
    site: &Site,
    expected: &Snapshot,
    format: BackupFormat,
    backup_dir: &Path,
    monitor: &Monitor<'_>,
) -> Result<String> {
    write_verified(
        client,
        site,
        expected,
        WritePlan::Clear(format),
        backup_dir,
        monitor,
    )
}

pub fn load_verified(
    client: &Arc<UltimateClient>,
    site: &Site,
    expected: &Snapshot,
    image: &Image,
    backup_dir: &Path,
    monitor: &Monitor<'_>,
) -> Result<String> {
    write_verified(
        client,
        site,
        expected,
        WritePlan::Load(image),
        backup_dir,
        monitor,
    )
}

// The DMA stream has been closed before this function is entered. The
// callback creates a new terminal, RAM disk name and FTP reader each time.
pub(super) fn verify_readback(
    monitor: &Monitor<'_>,
    mut capture: impl FnMut(&str) -> Capture<String>,
) -> Result<String> {
    const ATTEMPTS: usize = 3;
    for attempt in 1..=ATTEMPTS {
        monitor.check()?;
        let phase = format!("Verification {attempt} of {ATTEMPTS}");
        let start = Instant::now();
        match capture(&phase) {
            Ok(note) => {
                monitor.check().map_err(|e| format!("{e}{note}"))?;
                return Ok(if attempt == 1 {
                    note
                } else {
                    format!(" Verified on attempt {attempt}.{note}")
                });
            }
            Err(CaptureError::Stop(reason)) => return Err(reason),
            Err(CaptureError::Transient(reason)) => {
                monitor.check()?;
                let detail = format!(
                    "{phase} interrupted after {} ms. {reason}",
                    start.elapsed().as_millis()
                );
                monitor.diagnostic(detail.clone());
                if attempt == ATTEMPTS {
                    return Err(detail);
                }
                monitor.stage(format!(
                    "Verification interrupted. Retrying readback {} of {ATTEMPTS}…",
                    attempt + 1
                ));
                // Give the independent remote session time to close. No key is replayed.
                for _ in 0..5 * attempt {
                    monitor.check()?;
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
    unreachable!()
}

fn write_verified(
    client: &Arc<UltimateClient>,
    site: &Site,
    expected: &Snapshot,
    plan: WritePlan<'_>,
    backup_dir: &Path,
    monitor: &Monitor<'_>,
) -> Result<String> {
    monitor.check()?;
    let _guard = client.lock_mount_changes()?;
    write_locked(client, site, expected, plan, backup_dir, monitor)
}

pub(in crate::ultimate) fn load_checkpoint_locked(
    client: &Arc<UltimateClient>,
    site: &Site,
    expected: &Snapshot,
    bytes: Vec<u8>,
    backup_dir: &Path,
    monitor: &Monitor<'_>,
) -> Result<String> {
    let extension = match mode(expected)? {
        Mode::Reu => "reu",
        Mode::GeoRam => "georam",
        Mode::Disabled => return Err("Expansion disabled.".into()),
    };
    if bytes.len() as u64 != capacity(expected)? {
        return Err("Checkpoint expansion length differs.".into());
    }
    let image = Image {
        bytes,
        extension,
        source: "Native checkpoint".into(),
    };
    write_locked(
        client,
        site,
        expected,
        WritePlan::Load(&image),
        backup_dir,
        monitor,
    )
}

fn write_locked(
    client: &Arc<UltimateClient>,
    site: &Site,
    expected: &Snapshot,
    plan: WritePlan<'_>,
    backup_dir: &Path,
    monitor: &Monitor<'_>,
) -> Result<String> {
    let format = plan.format(mode(expected)?)?;
    let size = capacity(expected)?;
    let extension = format.extension();
    let label = format.label();
    if matches!(plan, WritePlan::Load(image) if image.byte_count() as u64 > size) {
        return Err("Image exceeds the configured expansion capacity.".into());
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let readback = dir.path().join(format!("verify.{extension}"));
    let (operation, completed) = match plan {
        WritePlan::Clear(_) => ("clear", "Cleared"),
        WritePlan::Load(_) => ("load", "Loaded"),
    };
    let backup = backup_dir.join(format!(
        "Before-{operation}-{}.{extension}",
        chrono::Utc::now().format("%Y%m%d-%H%M%S-%f")
    ));
    monitor.step(WriteStep::Backup)?;
    let warning = export_locked(
        client,
        site,
        expected,
        &backup,
        Purpose::Save { replace: false },
        monitor,
        "Backup",
    )?;
    if !warning.is_empty() {
        return Err(format!(
            "Stopped before DMA. Backup: {}{warning}",
            backup.display()
        ));
    }
    let mut wanted = fs::read(&backup).map_err(|e| e.to_string())?;
    if wanted.len() as u64 != size {
        return Err("Invalid expansion backup size.".into());
    }
    monitor.check()?;
    // The FTP backup may take long enough for another client to change the mapping.
    monitor.stage("Rechecking expansion and cartridge settings…");
    check_settings(client, expected, monitor)?;
    monitor.step(WriteStep::Dma)?;
    monitor.stage("Connecting to the Ultimate DMA service…");
    let original = wanted.clone();
    let count = plan.prepare(&mut wanted)?;
    let _activity = client.activity().map_err(|e| e.to_string())?;
    let stream = connect(site, &expected.firmware)?;
    let root = Remote::open(site.clone(), "/".into()).map_err(|e| e.to_string())?;
    active(&root, client)?;
    monitor.check()?;
    // Pin the exact recovery bytes even if the file is subsequently edited.
    (monitor.report)(Update::Backup(Arc::new(Image {
        source: backup.display().to_string(),
        bytes: original,
        extension,
    })));
    monitor.stage(format!("DMA {operation} · Sending bytes to {label}…"));
    monitor.check()?;
    let transfer = || -> Result<String> {
        let sent = send_dma(stream, &expected.firmware, &wanted[..count], monitor)?;
        monitor
            .check()
            .map_err(|e| format!("{e} Sent {sent} of {count} bytes. Verification incomplete."))?;
        monitor.step(WriteStep::Verify)?;
        verify_readback(monitor, |phase| {
            export_locked(
                client,
                site,
                expected,
                &readback,
                Purpose::Verify(&wanted),
                monitor,
                phase,
            )
        })
    };
    let note = transfer().map_err(|e| {
        format!(
            "{e} {label} memory may have changed. Original image: {}",
            backup.display()
        )
    })?;
    Ok(format!(
        "{completed} {count} bytes and verified all {size} bytes. Original image: {}{note}",
        backup.display()
    ))
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    fn linux_image_round_trip(dir: &Path) {
        let monitor = Monitor::default();
        let size = 128 * 1024;
        for (setting, mode, extension) in [
            ("Enabled", Mode::Reu, "REU"),
            ("GeoRAM Mode", Mode::GeoRam, "georam"),
        ] {
            let config: Snapshot = serde_json::from_value(serde_json::json!({
                "version":1,"product":"C64 Ultimate","firmware":"1.2.1","created":"","name":"","description":"",
                "settings":{"REU Settings":{"RAM Expansion Unit":setting,"REU Size":"128 KB"}}
            })).unwrap();
            let path = dir.join(format!("Mémoire 1.{extension}"));
            let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            let save = |bytes: &[u8], replace| {
                download(bytes, &path, bytes.len() as u64, replace, &monitor, || {
                    Ok(())
                })
            };
            save(&data, false).unwrap();
            assert!(save(b"keep", false).is_err());
            let backup = Image::local(&path, &config, &monitor).unwrap();
            assert_eq!(backup.bytes, data);
            assert!(backup.can_restore(mode, size));
            assert!(backup.can_restore(Mode::Disabled, size));
            assert!(!backup.can_restore(mode, size * 2));
            save(b"short", true).unwrap();
            let short = Image::local(&path, &config, &monitor).unwrap();
            assert!(!short.can_restore(mode, size));
            let mut restored = vec![0; size as usize];
            WritePlan::Load(&backup).prepare(&mut restored).unwrap();
            assert_eq!(restored, data);
            fs::remove_file(path).unwrap();
            assert_eq!(dir.read_dir().unwrap().count(), 0);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_local_expansion_images_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        linux_image_round_trip(dir.path());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a disposable mounted GVfs SMB share in MC_REU_SMB_TEST_DIR"]
    fn linux_smb_expansion_images_round_trip() {
        let root = std::env::var_os("MC_REU_SMB_TEST_DIR").unwrap();
        assert!(crate::fsops::linux_smb::on_share(Path::new(&root)));
        let dir = tempfile::tempdir_in(root).unwrap();
        linux_image_round_trip(dir.path());
        dir.close().unwrap();
    }

    #[test]
    #[ignore = "requires MC_REU_HOST, MC_REU_DEVICE_ID and MC_GEORAM_REFERENCE. Remote readback only"]
    fn live_verification_reconnect_without_dma() -> Result<()> {
        use crate::{ftp, net};
        let host = std::env::var("MC_REU_HOST").map_err(|e| e.to_string())?;
        let id = std::env::var("MC_REU_DEVICE_ID").map_err(|e| e.to_string())?;
        let known = std::env::var_os("MC_GEORAM_REFERENCE")
            .ok_or("Provide the known, unchanged expansion image")?;
        let bytes = fs::read(known).map_err(|e| e.to_string())?;
        let site = Site::parse_url(&format!("ftp://anonymous@{host}")).unwrap();
        let client = UltimateClient::new(&host, 80, "")?;
        let info = client.info()?;
        assert_eq!(info.product, "C64 Ultimate");
        assert!(!id.is_empty() && info.unique_id.as_deref() == Some(&id));
        net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
        let client = ftp::register_ultimate(&site, client).map_err(|e| e.to_string())?;
        let expected = client.configuration()?.snapshot;
        assert_eq!(capacity(&expected)?, bytes.len() as u64);
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let file = dir.path().join("verify.georam");
        let monitor = Monitor {
            cancelled: Arc::default(),
            report: &|event| {
                if let Update::Stage(stage) = event {
                    eprintln!("{stage}");
                }
            },
        };
        let mut calls = 0;
        let note = {
            let _guard = client.lock_mount_changes()?;
            verify_readback(&monitor, |phase| {
                calls += 1;
                if calls == 1 {
                    // Simulate loss after the initial browser repaint, before issuing any keys.
                    let mut connection = Terminal::connect(&site)?;
                    connection.exchange("", Expected::Browser, &monitor)?;
                    connection
                        .0
                        .shutdown(std::net::Shutdown::Both)
                        .map_err(|e| e.to_string())?;
                    return connection.receive(Expected::Filename, &monitor);
                }
                export_locked(
                    &client,
                    &site,
                    &expected,
                    &file,
                    Purpose::Verify(&bytes),
                    &monitor,
                    phase,
                )
            })?
        };
        net::disconnect(&site);
        assert_eq!(calls, 2);
        assert!(!note.contains("cleanup"));
        assert!(expected.settings == client.configuration()?.snapshot.settings);
        eprintln!(
            "Reconnected. Matched {} original bytes, settings unchanged.",
            bytes.len()
        );
        Ok(())
    }

    #[test]
    fn reu_verification_retries_only_transient_captures() {
        let mut attempts = vec![];
        let note = verify_readback(&Monitor::default(), |phase| {
            attempts.push(phase.to_owned());
            if attempts.len() < 3 {
                Err(CaptureError::Transient("timeout".into()))
            } else {
                Ok(String::new())
            }
        })
        .unwrap();
        assert_eq!(
            attempts,
            [
                "Verification 1 of 3",
                "Verification 2 of 3",
                "Verification 3 of 3"
            ]
        );
        assert!(note.contains("attempt 3"));
        let mut calls = 0;
        let error = verify_readback(&Monitor::default(), |_| {
            calls += 1;
            Err(CaptureError::Transient("disconnected".into()))
        })
        .unwrap_err();
        assert_eq!(calls, 3);
        assert!(error.contains("3 of 3"));
    }

    #[test]
    fn georam_verification_stops_on_cancellation_or_conflict() {
        for reason in [UNEXPECTED, "Expansion settings changed.", "Overwrite?"] {
            let mut attempts = 0;
            let err = verify_readback(&Monitor::default(), |_| {
                attempts += 1;
                Err(CaptureError::Stop(reason.into()))
            })
            .unwrap_err();
            assert_eq!(attempts, 1);
            assert_eq!(err, reason);
        }
        let monitor = Monitor::default();
        let mut calls = 0;
        let err = verify_readback(&monitor, |_| {
            calls += 1;
            monitor.cancelled.store(true, Ordering::Relaxed);
            Err(CaptureError::Transient("connection reset".into()))
        })
        .unwrap_err();
        assert_eq!(calls, 1);
        assert!(err.contains("cancelled"));
    }

    #[test]
    fn georam_recovery_needs_matching_capacity_and_mode() {
        let saved = Image {
            source: "original.georam".into(),
            extension: "georam",
            bytes: vec![0; 131072],
        };
        assert!(saved.can_restore(Mode::GeoRam, 131072));
        assert!(saved.can_restore(Mode::Disabled, 131072));
        assert!(!saved.can_restore(Mode::Reu, 131072));
        assert!(!saved.can_restore(Mode::GeoRam, 262144));
    }

    #[test]
    fn georam_clear_uses_matching_backups_and_rejects_wrong_mode() {
        let geo = WritePlan::Clear(BackupFormat::GeoRam);
        let reu = WritePlan::Clear(BackupFormat::Reu);
        for mode in [Mode::Disabled, Mode::GeoRam] {
            assert_eq!(geo.format(mode).unwrap().extension(), "georam");
        }
        assert!(geo.format(Mode::Reu).is_err());
        assert!(reu.format(Mode::GeoRam).is_err());
        assert_eq!(reu.format(Mode::Disabled).unwrap().extension(), "reu");
        let mut bytes = vec![0xff; 128 * 1024];
        assert_eq!(geo.prepare(&mut bytes).unwrap(), 128 * 1024);
        assert!(bytes.iter().all(|b| *b == 0));
    }

    #[test]
    fn reu_clear_zeros_every_configured_byte_and_detects_an_incomplete_clear() {
        for size in [128 * 1024, 512 * 1024, LIMIT] {
            let mut wanted = vec![0xa5; size];
            let count = WritePlan::Clear(BackupFormat::Reu)
                .prepare(&mut wanted)
                .unwrap();
            assert_eq!(count, size);
            assert!(wanted.iter().all(|&b| b == 0));
            let mut actual = wanted.clone();
            actual[size - 1] = 1;
            assert!(compare(&wanted, &actual).is_err());
        }
    }

    #[test]
    fn georam_load_pins_bytes_and_preserves_tail() {
        let mut config:Snapshot=serde_json::from_value(serde_json::json!({
            "version":1,"product":"C64 Ultimate","firmware":"1.2.1","created":"","name":"","description":"",
            "settings":{"REU Settings":{"RAM Expansion Unit":"GeoRAM Mode","REU Size":"128 KB"}}
        })).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("disk.GeOrAm");
        let monitor = Monitor::default();
        let data = vec![0xa5; CHUNK + 1];
        fs::write(&path, &data).unwrap();
        let image = Image::local(&path, &config, &monitor).unwrap();
        assert!(image.is_georam());
        let mut wanted = vec![0x55; 131072];
        for bad_size in [0, 131073] {
            fs::write(&path, vec![1; bad_size]).unwrap();
            assert!(Image::local(&path, &config, &monitor).is_err());
        }
        assert_eq!(
            WritePlan::Load(&image).prepare(&mut wanted).unwrap(),
            data.len()
        );
        assert_eq!(&wanted[..data.len()], data);
        assert!(wanted[data.len()..].iter().all(|&b| b == 0x55));
        assert!(Mode::GeoRam.accepts_remote("/SD/GEOS/Disk.GEORAM"));
        assert!(!Mode::GeoRam.accepts_remote("/SD/../Disk.georam"));
        fs::write(&path, &data).unwrap();
        let settings = config.settings.get_mut("REU Settings").unwrap();
        settings.insert("RAM Expansion Unit".into(), "Enabled".into());
        assert!(Image::local(&path, &config, &monitor).is_err());
    }

    #[test]
    fn reu_short_load_still_preserves_the_tail() {
        let mut wanted = [0x55; 8];
        let image = Image::read(
            "test".into(),
            &[1, 2, 3][..],
            3,
            8,
            "reu",
            &Monitor::default(),
        )
        .unwrap();
        assert_eq!(WritePlan::Load(&image).prepare(&mut wanted).unwrap(), 3);
        assert_eq!(wanted, [1, 2, 3, 0x55, 0x55, 0x55, 0x55, 0x55]);
    }

    #[test]
    fn reu_dma_frames_cover_all_banks_without_wrapping() {
        for len in [1, CHUNK, CHUNK + 1, 131_073, LIMIT] {
            let input: Vec<_> = (0..len).map(|i| (i % 251) as u8).collect();
            let mut wire = Vec::new();
            assert_eq!(
                write_image(&mut wire, &input, &Monitor::default()).unwrap(),
                len
            );
            let mut stream = wire.as_slice();
            let mut address = 0;
            while !stream.is_empty() {
                assert_eq!(&stream[..2], &[0x07, 0xff]);
                let n = u16::from_le_bytes([stream[2], stream[3]]) as usize;
                let pos = u32::from_le_bytes([stream[4], stream[5], stream[6], 0]) as usize;
                assert_eq!(pos, address);
                assert!(n > 3 && n <= CHUNK + 3);
                address += n - 3;
                assert_eq!(&stream[7..4 + n], &input[pos..address]);
                stream = &stream[4 + n..];
            }
            assert_eq!(address, len);
        }
    }

    #[test]
    fn reu_rejects_invalid_sources_and_reports_first_different_byte() {
        for (length, capacity) in [(0, 4), (4, 3), (2, 4), (5, 5)] {
            assert!(
                Image::read(
                    "x".into(),
                    &[1u8; 4][..],
                    length,
                    capacity,
                    "reu",
                    &Monitor::default()
                )
                .is_err()
            );
        }
        assert!(write_image(&mut Vec::new(), &[], &Monitor::default()).is_err());
        assert!(compare(&[1, 2], &[1]).is_err());
        assert!(
            compare(&[3, 4, 5], &[3, 4, 6])
                .unwrap_err()
                .contains("$000002")
        );
        assert!(compare(&[1, 2], &[1, 2]).is_ok());
    }

    #[test]
    fn georam_cancel_stops_at_each_step_before_proceeding() {
        for stop in [WriteStep::Backup, WriteStep::Dma, WriteStep::Verify] {
            let cancelled = Arc::new(AtomicBool::new(false));
            let monitor = Monitor {
                cancelled: cancelled.clone(),
                report: &|event| {
                    if matches!(event,Update::Step(step) if step==stop) {
                        cancelled.store(true, Ordering::Relaxed);
                    }
                },
            };
            for step in [WriteStep::Backup, WriteStep::Dma, WriteStep::Verify] {
                let result = monitor.step(step);
                if step == stop {
                    assert!(result.is_err());
                    break;
                }
                result.unwrap();
            }
        }
    }

    #[test]
    fn reu_cancel_stops_at_a_frame_boundary_and_restore_recovers_all_bytes() {
        let original = vec![0x42; CHUNK * 3];
        let mut ram = original.clone();
        let snapshot = Image {
            source: "backup.reu".into(),
            extension: "reu",
            bytes: original.clone(),
        };
        let flag = Arc::new(AtomicBool::new(false));
        let monitor = Monitor {
            cancelled: flag.clone(),
            report: &|update| {
                if matches!(update,Update::Bytes{done,..} if done == CHUNK as u64) {
                    flag.store(true, Ordering::Relaxed);
                }
            },
        };
        let mut wire = Vec::new();
        let sent = write_image(&mut wire, &vec![0; ram.len()], &monitor).unwrap();
        assert_eq!(sent, CHUNK);
        assert_eq!(wire.len(), CHUNK + 7);
        ram[..sent].copy_from_slice(&wire[7..]);
        assert!(compare(&original, &ram).is_err());
        assert_eq!(write_image(&mut wire, &original, &monitor).unwrap(), 0);
        WritePlan::Load(&snapshot).prepare(&mut ram).unwrap();
        compare(&original, &ram).unwrap();
    }

    #[test]
    fn reu_stops_at_first_failed_dma_frame() {
        let mut wire = [0u8; CHUNK + 7];
        let error =
            write_image(&mut &mut wire[..], &vec![0; CHUNK * 3], &Monitor::default()).unwrap_err();
        assert!(error.contains(&CHUNK.to_string()));
    }
}
