//! Run this test by itself on an idle stock BASIC machine configured for the Freeze interface.
use monkey_commander_infra::ultimate::{
    MachineAction, MediaAction, MediaSource, SidControl, UltimateClient,
};
use std::{
    env,
    error::Error,
    thread,
    time::{Duration, Instant},
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn looping_rsid() -> Vec<u8> {
    // This self-running tune increments $10F0 once per frame and never scans the keyboard.
    let mut sid = vec![0; 124];
    sid[0..4].copy_from_slice(b"RSID");
    for (offset, value) in [(4, 2u16), (6, 124), (10, 0x1000), (14, 1), (16, 1)] {
        sid[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
    }
    sid[22..34].copy_from_slice(b"MC SID PROBE");
    sid.extend_from_slice(&[
        0x00, 0x10, // PRG load address
        0x78, // SEI
        0xa9, 0x0f, 0x8d, 0x18, 0xd4, // master volume
        0xa9, 0x15, 0x8d, 0x01, 0xd4, // voice 1 frequency
        0xa9, 0xf0, 0x8d, 0x06, 0xd4, // sustain
        0xa9, 0x21, 0x8d, 0x04, 0xd4, // gated sawtooth
        0xad, 0x12, 0xd0, 0xd0, 0xfb, // wait for raster low byte zero
        0xee, 0xf0, 0x10, // increment the playback counter
        0xad, 0x12, 0xd0, 0xf0, 0xfb, // wait until the raster moves
        0x4c, 0x15, 0x10, // repeat
    ]);
    sid
}

#[test]
#[ignore = "replaces the running program on MONKEY_ULTIMATE_HOST and soft-resets it to BASIC"]
fn pause_resume_and_stop_keyboardless_sid() -> Result {
    let host = env::var("MONKEY_ULTIMATE_HOST")?;
    let password = env::var("MONKEY_ULTIMATE_PASSWORD").unwrap_or_default();
    let client = UltimateClient::new(&host, 80, &password)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into();
    let read = |addr: &str, size| -> Result<Vec<u8>> {
        Ok(agent
            .get(format!(
                "http://{host}/v1/machine:readmem?address={addr}&length={size}"
            ))
            .header("X-Password", &password)
            .call()?
            .body_mut()
            .read_to_vec()?)
    };
    let check_playing = |expected| -> Result {
        let mut ticks = Vec::new();
        for _ in 0..4 {
            thread::sleep(Duration::from_millis(135));
            let bytes = read("10f0", 1)?;
            if bytes.len() != 1 {
                return Err("Incomplete playback counter".into());
            }
            ticks.push(bytes[0]);
        }
        println!("Expected playing={expected}, playback counters {ticks:?}");
        if ticks.windows(2).any(|w| w[0] != w[1]) != expected {
            return Err("Unexpected playback counter progression".into());
        }
        Ok(())
    };
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("mc-probe.sid");
    std::fs::write(&file, looping_rsid())?;
    client.perform(MediaAction::PlaySid, &MediaSource::Local(file))?;
    let result = (|| -> Result {
        thread::sleep(Duration::from_secs(2));
        check_playing(true)?;
        for expected in [false, true, false] {
            client.control_sid(SidControl::PauseResume)?;
            thread::sleep(Duration::from_millis(300));
            check_playing(expected)?;
        }
        client.control_sid(SidControl::Stop)?;
        let until = Instant::now() + Duration::from_secs(10);
        while !read("0400", 1000)?
            .windows(6)
            .any(|w| w == [18, 5, 1, 4, 25, 46])
        {
            if Instant::now() > until {
                return Err("Stop did not return to BASIC READY.".into());
            }
            thread::sleep(Duration::from_millis(250));
        }
        check_playing(false)
    })();
    if result.is_err() {
        client.machine(MachineAction::Reset)?;
    }
    result
}
