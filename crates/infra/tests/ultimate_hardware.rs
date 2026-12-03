//! Set MONKEY_ULTIMATE_HOST to the device address, then run
//! `cargo test -p monkey-commander-infra --test ultimate_hardware -- --ignored --nocapture`.
//! This replaces the running C64 program, uses a disposable image in /Temp,
//! and requires an empty drive A at IEC 8.
//! To check a PRG and SEQ imported with F5, run `support/verify_ultimate_iec.py`
//! on the finished spare. It reads both files through IEC and compares C64 RAM.
#[path = "support/ultimate_media.rs"]
mod ultimate_media;

use monkey_commander_core::{Waker, ports::FileOps};
use monkey_commander_domain::{
    ops::OpSpec,
    remote::{Protocol, Site},
};
use monkey_commander_infra::{fsops::StdFileOps, net, ultimate::*};
use std::{
    env,
    error::Error,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn drive_a(client: &UltimateClient) -> Result<DriveStatus> {
    let drives = client.drives()?;
    if drives
        .iter()
        .any(|d| d.drive != Drive::A && d.enabled && d.bus_id == Some(8))
    {
        return Err("Another enabled drive is using bus ID 8".into());
    }
    drives
        .into_iter()
        .find(|d| d.drive == Drive::A && d.enabled && d.bus_id == Some(8))
        .ok_or_else(|| "Drive A must be enabled and configured as device 8".into())
}

fn mounted(drive: &DriveStatus) -> String {
    if drive.image_file.starts_with('/') || drive.image_file.is_empty() {
        return drive.image_file.clone();
    }
    format!(
        "{}/{}",
        drive.image_path.trim_end_matches('/'),
        drive.image_file
    )
}

fn expect_disk(client: &UltimateClient, expected: &str) -> Result {
    let actual = mounted(&drive_a(client)?);
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(format!("Drive A reports {actual:?}; expected {expected:?}").into());
    }
    Ok(())
}

// The firmware refuses to eject a disk while its 1541 writes are still being flushed.
fn eject_scratch(client: &UltimateClient, path: &str) -> Result {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        expect_disk(client, path)?;
        match client.eject(Drive::A) {
            Ok(()) => return expect_disk(client, ""),
            Err(error)
                if error.to_ascii_lowercase().contains("modified") && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(500));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn wait_for_screen(agent: &ureq::Agent, screen_url: &str, password: &str, message: &str) -> Result {
    let codes: Vec<_> = message
        .bytes()
        .map(|b| if b.is_ascii_uppercase() { b - b'@' } else { b })
        .collect();
    let until = Instant::now() + Duration::from_secs(45);
    loop {
        let mut request = agent.get(screen_url);
        if !password.is_empty() {
            request = request.header("X-Password", password);
        }
        let screen = request
            .call()?
            .body_mut()
            .with_config()
            .limit(1000)
            .read_to_vec()?;
        if screen.len() != 1000 {
            return Err("Expected 1000 bytes of C64 screen RAM".into());
        }
        if screen.windows(codes.len()).any(|text| text == codes) {
            println!("C64 screen confirmed {message}");
            return Ok(());
        }
        if Instant::now() >= until {
            let rows: Vec<_> = screen
                .chunks(40)
                .map(|row| {
                    row.iter()
                        .map(|b| match b & 0x7f {
                            b @ 1..=26 => (b + b'@') as char,
                            b @ 32..=63 => b as char,
                            _ => ' ',
                        })
                        .collect::<String>()
                        .trim()
                        .to_string()
                })
                .filter(|row| row.starts_with("MC ") || row.contains("ERROR"))
                .collect();
            return Err(format!("Timed out waiting for {message}. C64 messages: {rows:?}").into());
        }
        thread::sleep(Duration::from_millis(400));
    }
}

fn copy_image(image: &Path, folder: &Path) -> Result {
    let spec = OpSpec::Copy {
        sources: vec![image.to_owned()],
        dest: folder.to_owned(),
        overwrite: false,
    };
    let mut job = StdFileOps.start(&spec, Waker::noop());
    let until = Instant::now() + Duration::from_secs(90);
    loop {
        job.poll();
        if let Some(done) = job.finished.take() {
            let summary = done?;
            if summary.contains(monkey_commander_domain::tr!(
                "пропущено существующих",
                "existing skipped"
            )) {
                return Err("Copy skipped an existing destination".into());
            }
            println!("F5 copy: {summary}");
            return Ok(());
        }
        if Instant::now() >= until {
            job.cancel.store(true, Ordering::Relaxed);
            return Err("Timed out copying the test image".into());
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn exercise(
    site: &Site,
    client: &UltimateClient,
    password: &str,
    scratch: &str,
    image: &Path,
) -> Result {
    let folder = site.path(scratch);
    let name = image
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Invalid test image name")?;
    let size = image.metadata()?.len();
    let path = format!("{}/{name}", scratch.trim_end_matches('/'));
    let destination = net::resolve(&site.path(&path))?;
    expect_disk(client, "")?;
    let list = || net::read_dir(&folder, &AtomicBool::new(false));
    if list()?.iter().any(|e| e.name.eq_ignore_ascii_case(name)) || destination.lstat()?.is_some() {
        return Err(format!("Scratch image already exists at {path}").into());
    }
    copy_image(image, &folder)?;
    let result: Result = (|| {
        if !list()?
            .iter()
            .any(|e| !e.is_dir && e.name.eq_ignore_ascii_case(name) && e.size == size)
        {
            return Err("The copied D64 was not listed with its original size".into());
        }
        let host = if site.host.contains(':') {
            format!("[{}]", site.host)
        } else {
            site.host.clone()
        };
        let screen_url = format!("http://{host}/v1/machine:readmem?address=0400&length=1000");
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into();
        let fixtures = image.parent().ok_or("Missing fixtures directory")?;
        for (mode, program, message) in [
            (MountMode::ReadWrite, "write.prg", "MC WRITE OK"),
            (MountMode::ReadOnly, "read.prg", "MC READ OK"),
        ] {
            expect_disk(client, "")?;
            client.perform(
                MediaAction::Mount {
                    drive: Drive::A,
                    mode,
                },
                &MediaSource::Device(path.clone()),
            )?;
            expect_disk(client, &path)?;
            println!("Mounted {path} in Drive A ({mode:?})");
            // Some firmware stages POST attachments by name. Give this run its own basenames.
            let upload = image.with_extension(program);
            std::fs::copy(fixtures.join(program), &upload)?;
            client.perform(MediaAction::RunPrg, &MediaSource::Local(upload))?;
            wait_for_screen(&agent, &screen_url, password, message)?;
            eject_scratch(client, &path)?;
        }
        Ok(())
    })();
    // A failed mount or a lost HTTP reply can leave the scratch disk in the drive.
    // Confirm ownership again before touching the drive or deleting its backing file.
    let cleanup: Result = (|| {
        let current = mounted(&drive_a(client)?);
        if !current.is_empty() {
            eject_scratch(client, &path)?;
        }
        expect_disk(client, "")?;
        if client
            .drives()?
            .iter()
            .any(|d| mounted(d).eq_ignore_ascii_case(&path))
        {
            return Err("Scratch image is still mounted".into());
        }
        destination.remove_file()?;
        if list()?.iter().any(|e| e.name.eq_ignore_ascii_case(name)) {
            return Err("Scratch image is still present after cleanup".into());
        }
        println!("Verified empty drive and removed {path}");
        Ok(())
    })();
    if let Err(e) = cleanup {
        return Err(format!("Test outcome: {result:?}; scratch cleanup at {path}: {e}").into());
    }
    result
}

#[test]
#[ignore = "requires an explicitly selected C64 Ultimate with an empty drive A; runs programs on the machine"]
fn copy_mount_write_remount_and_read() -> Result {
    let host = env::var("MONKEY_ULTIMATE_HOST")?;
    let scratch = env::var("MONKEY_ULTIMATE_SCRATCH").unwrap_or_else(|_| "/Temp".into());
    let password = env::var("MONKEY_ULTIMATE_PASSWORD").unwrap_or_default();
    let client = UltimateClient::new(&host, 80, &password)?;
    let fixtures = tempfile::tempdir()?;
    let image = ultimate_media::create(fixtures.path(), 8)?;
    let site = Site {
        protocol: Protocol::Ftp,
        user: "anonymous".into(),
        host,
        port: 21,
    };
    let info = client.info()?;
    println!("{} firmware {}", info.product, info.firmware_version);
    net::connect(
        &site,
        net::Login {
            password: Some(password.clone()),
            ..Default::default()
        },
        None,
    )
    .map_err(|e| e.to_string())?;
    let result = exercise(&site, &client, &password, &scratch, &image);
    net::disconnect(&site);
    result
}

#[test]
#[ignore = "read-only panel navigation timing on a connected Ultimate FTP server"]
fn ftp_directory_cache_timing() -> Result {
    use monkey_commander_core::panel::Panel;

    let site = Site {
        protocol: Protocol::Ftp,
        host: env::var("MONKEY_ULTIMATE_HOST")?,
        port: 21,
        user: "anonymous".into(),
    };
    net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
    let dir = env::var("MONKEY_FTP_DIRECTORY").unwrap_or_else(|_| "/SD/OneLoad64".into());
    let start = Instant::now();
    let mut pane = Panel::new(site.path(&dir), false, monkey_commander_infra::services(Waker::noop()));
    pane.wait_loaded();
    assert!(pane.error.is_none(), "{:?}", pane.error);
    let first = start.elapsed();
    let files = pane.files;
    assert!(files > 0);
    pane.go_up()?;
    pane.wait_loaded();
    assert!(pane.error.is_none(), "{:?}", pane.error);
    let start = Instant::now();
    pane.go_back()?;
    pane.wait_loaded();
    let back = start.elapsed();
    assert_eq!(pane.files, files);
    let start = Instant::now();
    pane.reload();
    pane.wait_loaded();
    assert!(pane.error.is_none(), "{:?}", pane.error);
    assert_eq!(pane.files, files);
    println!("{dir}, {files} files: first {first:.2?}, Back {back:.2?}, Refresh {:.2?}", start.elapsed());
    net::disconnect(&site);
    Ok(())
}
