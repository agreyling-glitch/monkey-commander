//! Opt-in, serial capture and restore tests for the physical Ultimate.
use monkey_commander_infra::ultimate::{MediaAction, MediaSource, UltimateClient};
use std::{env, path::PathBuf};

fn client() -> Result<UltimateClient, String> {
    UltimateClient::new(
        &env::var("MONKEY_ULTIMATE_HOST").map_err(|e| e.to_string())?,
        80,
        &env::var("MONKEY_ULTIMATE_PASSWORD").unwrap_or_default(),
    )
}

#[test]
#[ignore = "captures the currently running supported game to a new local CRT"]
fn capture_current_game() -> Result<(), String> {
    let path = PathBuf::from(env::var("MONKEY_FREEZE_FILE").map_err(|e| e.to_string())?);
    if path.exists() {
        return Err("Choose a new capture path".into());
    }
    client()?.freeze_to_crt(&path)
}

#[test]
#[ignore = "replaces the running game with the specified restore or test CRT"]
fn boot_test_crt() -> Result<(), String> {
    let path = PathBuf::from(env::var("MONKEY_FREEZE_FILE").map_err(|e| e.to_string())?);
    client()?.perform(MediaAction::RunCrt, &MediaSource::Local(path))
}

#[test]
#[ignore = "boots the disposable raster counter and then its newly captured CRT"]
fn counter_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    use std::{fs, thread, time::Duration};
    let folder = tempfile::tempdir()?;
    let start = folder.path().join("counter.crt");
    let frozen = folder.path().join("checkpoint.crt");
    let mut image = vec![0u8; 64 + 16 + 8192];
    image[..16].copy_from_slice(b"C64 CARTRIDGE   ");
    image[19] = 64;
    image[20] = 1;
    image[23] = 19;
    image[25] = 1;
    image[64..80].copy_from_slice(b"CHIP\x00\x00\x20\x10\x00\x00\x00\x00\x80\x00\x20\x00");
    let program = include_bytes!("support/freeze_counter.bin");
    image[80..80 + program.len()].copy_from_slice(program);
    fs::write(&start, image)?;
    let client = client()?;
    let host = env::var("MONKEY_ULTIMATE_HOST")?;
    let password = env::var("MONKEY_ULTIMATE_PASSWORD").unwrap_or_default();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(4)))
        .build()
        .into();
    let read = |address: &str, count: usize| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        Ok(agent
            .get(format!(
                "http://{host}/v1/machine:readmem?address={address}&length={count}"
            ))
            .header("X-Password", &password)
            .call()?
            .body_mut()
            .read_to_vec()?)
    };
    let write = |address: &str, data: &[u8]| -> Result<(), Box<dyn std::error::Error>> {
        let reply = agent
            .post(format!(
                "http://{host}/v1/machine:writemem?address={address}"
            ))
            .header("X-Password", &password)
            .header("Content-Type", "application/octet-stream")
            .send(data)?
            .body_mut()
            .read_to_string()?;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&reply)?["errors"],
            serde_json::json!([])
        );
        Ok(())
    };
    client.perform(MediaAction::RunCrt, &MediaSource::Local(start))?;
    thread::sleep(Duration::from_secs(2));
    assert_eq!(read("7c50", 16)?, b"MC-FREEZE-TEST01");
    write("c100", &[1, 0xab, 0x41])?;
    client.freeze_to_crt(&frozen)?;
    // Prove that the boot returns to the checkpoint rather than continuing in residual RAM.
    write("c100", &[1, 0, 0])?;
    client.perform(MediaAction::RunCrt, &MediaSource::Local(frozen))?;
    thread::sleep(Duration::from_secs(2));
    assert_eq!(read("c100", 3)?, [1, 0xab, 0x41]);
    write("c104", &[0x80])?;
    thread::sleep(Duration::from_millis(150));
    let sampled = read("c104", 7)?;
    assert_eq!(&sampled[..4], &[0, 0x12, 0x34, 0x56]);
    assert_eq!(sampled[4] & 5, 1, "carry set, IRQ enabled");
    assert_eq!(&sampled[5..], &[0xb7, 3], "hidden RAM and colour RAM");
    write("c100", &[0])?;
    thread::sleep(Duration::from_millis(180));
    assert_ne!(
        read("c101", 2)?,
        [0xab, 0x41],
        "raster counter must advance after restore"
    );
    println!(
        "Restored counter $41AB, A/X/Y, carry, hidden RAM and colour RAM; raster counter advanced."
    );
    Ok(())
}

/// The old freezer passed a two-second counter test but Wizball locked up
/// several seconds later, often when it switched raster lists between screens.
#[test]
#[ignore = "captures the current PAL Wizball game, checks it for two minutes, boots that checkpoint and repeats"]
fn wizball_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    let client = client()?;
    let host = env::var("MONKEY_ULTIMATE_HOST")?;
    let password = env::var("MONKEY_ULTIMATE_PASSWORD").unwrap_or_default();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(4)))
        .build()
        .into();
    let read = |a: &str, n: usize| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let url = format!("http://{host}/v1/machine:readmem?address={a}&length={n}");
        let bytes = agent
            .get(url)
            .header("X-Password", &password)
            .call()?
            .body_mut()
            .read_to_vec()?;
        assert_eq!(bytes.len(), n);
        Ok(bytes)
    };
    let verify = |stage: &str| -> Result<(), Box<dyn std::error::Error>> {
        let start = Instant::now();
        let mut graphics = std::collections::HashSet::new();
        for interval in 0..=12 {
            thread::sleep(
                (start + Duration::from_secs(interval * 10))
                    .saturating_duration_since(Instant::now()),
            );
            // The game can briefly map KERNAL ROM over the vectors. Require
            // the game vectors to return before checking the raster heartbeat.
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let vectors = read("fffa", 6)?;
                if vectors[..2] == [0x66, 0x7c] && vectors[4..] == [0x78, 0x7c] {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "{stage}: game vectors did not return at {} seconds: {vectors:02x?}",
                    interval * 10
                );
                thread::sleep(Duration::from_millis(47));
            }
            let first = read("b1d0", 1)?;
            let deadline = Instant::now() + Duration::from_secs(1);
            while read("b1d0", 1)? == first {
                assert!(
                    Instant::now() < deadline,
                    "{stage}: Wizball stopped dispatching raster interrupts at {} seconds",
                    interval * 10
                );
                thread::sleep(Duration::from_millis(13));
            }
            graphics.insert(read("d000", 8)?);
            if interval == 3 || interval == 7 {
                let event = if interval == 3 { "fire" } else { "right" };
                let body = serde_json::json!({"events":[{"kind":"joystick","port":2,"inputs":[event],"transition":"tap"}]});
                let mut reply = agent
                    .post(format!("http://{host}/v1/machine:input"))
                    .header("X-Password", &password)
                    .header("Content-Type", "application/json")
                    .send(body.to_string().as_bytes())?;
                let ack: serde_json::Value =
                    serde_json::from_str(&reply.body_mut().read_to_string()?)?;
                assert_eq!(ack["errors"], serde_json::json!([]));
            }
        }
        assert!(
            graphics.len() > 1,
            "{stage}: sprite positions never changed"
        );
        println!(
            "{stage}: interrupts stayed active for 120 seconds with {} different sprite samples",
            graphics.len()
        );
        Ok(())
    };
    let dir = tempfile::tempdir()?;
    let checkpoint = dir.path().join("Wizball.crt");
    client.freeze_to_crt(&checkpoint)?;
    println!("Saved checkpoint, checking live play");
    verify("After capture")?;
    client.perform(MediaAction::RunCrt, &MediaSource::Local(checkpoint))?;
    thread::sleep(Duration::from_secs(3));
    verify("After loading")?;
    Ok(())
}
