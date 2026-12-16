//! Phase 3A. All tests are opt-in. Supply MONKEY_ULTIMATE_HOST for the device
//! and MONKEY_AR_DISK + MONKEY_AR_ENTRY for a local copy of a standard save disk.
//! Verified on a PAL C64 Ultimate 1.2.1 with Action Replay Professional v5.
//! Start the cartridge, choose F7, inject the crunched PRG at $0801 and RUN.
//! Trigger the physical freezer. Choose F1, C (standard save) on a writable
//! scratch D64 in drive 8. Wait for DOS success and copy the D64 via FTP.
//! Eject and reboot to stock BASIC before testing the standalone restore.
//! Only run the restore test with a trusted backup. It replaces the running game.
use monkey_commander_infra::{
    ultimate::action_replay,
    ultimate::{MediaAction, MediaSource, UltimateClient},
};
use std::{env, fs, thread, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn backup() -> Result<Vec<u8>> {
    let path = env::var("MONKEY_AR_DISK")?;
    let name = env::var("MONKEY_AR_ENTRY")?;
    if name.trim().is_empty() || fs::metadata(&path)?.len() != 174848 {
        return Err("Expected a named backup on a 35-track D64".into());
    }
    let disk = fs::read(path)?;
    let data = action_replay::extract(&disk, &name)?;
    println!("{} bytes", data.len());
    Ok(data)
}

#[test]
#[ignore = "read-only, expects the physical Action Replay v5 freezer menu to be open"]
fn detect_manual_freezer() -> Result<()> {
    let client = UltimateClient::new(
        &env::var("MONKEY_ULTIMATE_HOST")?,
        80,
        &env::var("MONKEY_ULTIMATE_PASSWORD").unwrap_or_default(),
    )?;
    assert_eq!(
        client.detect_action_replay()?,
        action_replay::Detection::Freezer
    );
    println!("Drive A preflight {:?}", client.check_replay_drive());
    Ok(())
}

#[test]
#[ignore = "local only, validates and extracts a named standard backup from a test D64"]
fn extract_standard_backup() -> Result<()> {
    backup().map(drop)
}

#[test]
#[ignore = "read-only, checks PAL OneLoad64 Frogger code, display and activity on the C64"]
fn verify_running_frogger() -> Result<()> {
    let host = env::var("MONKEY_ULTIMATE_HOST")?;
    let password = env::var("MONKEY_ULTIMATE_PASSWORD").unwrap_or_default();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(4)))
        .build()
        .into();
    let read = |addr: u16, n: usize| -> Result<Vec<u8>> {
        let bytes = agent
            .get(format!(
                "http://{host}/v1/machine:readmem?address={addr:04x}&length={n}"
            ))
            .header("X-Password", &password)
            .call()?
            .body_mut()
            .read_to_vec()?;
        assert_eq!(bytes.len(), n);
        Ok(bytes)
    };
    // Action Replay Fastload replaces the BRK vector. Do not reuse the native
    // capture hook, which needs stock KERNAL vectors and an idle workspace.
    for (a, crc) in [
        (0x5c70, 0x1054a454),
        (0x97b0, 0xf608bd19),
        (0x6000, 0x0f5c5e0a),
    ] {
        assert_eq!(
            crc32fast::hash(&read(a, 32)?),
            crc,
            "Frogger code at {a:04x}"
        );
    }
    let screen = read(0x0400, 1000)?;
    for _ in 0..3 {
        let before = read(0x4005, 32)?;
        thread::sleep(Duration::from_millis(600));
        assert_eq!(read(0xd011, 1)?[0] & 0x7f, 0x1b, "Unexpected display mode");
        assert_ne!(read(0x4005, 32)?, before, "No movement");
    }
    assert_ne!(read(0x0400, 1000)?, screen, "Screen RAM did not change");
    Ok(())
}

#[test]
#[ignore = "replaces the C64 session with the named trusted Action Replay Frogger backup"]
fn restore_standard_backup() -> Result<()> {
    let data = backup()?;
    let client = UltimateClient::new(
        &env::var("MONKEY_ULTIMATE_HOST")?,
        80,
        &env::var("MONKEY_ULTIMATE_PASSWORD").unwrap_or_default(),
    )?;
    if client.video_standard()?.current != "PAL" {
        return Err("Expected PAL".into());
    }
    client.perform(
        MediaAction::RunPrg,
        &MediaSource::Memory {
            path: "frogger-save.prg".into(),
            bytes: data.into(),
        },
    )?;
    thread::sleep(Duration::from_secs(6));
    verify_running_frogger()
}

#[test]
#[ignore = "local only, validates a complete two-part MONKEY_AR_DISK"]
fn validate_pair() -> Result<()> {
    let disk = fs::read(env::var("MONKEY_AR_DISK")?)?;
    action_replay::validate_disk(&disk)?;
    Ok(())
}
