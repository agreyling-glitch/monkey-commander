//! Opt-in hardware round trips with user-supplied OneLoad64 v5 images.
use super::*;
use crate::{ftp, net, ultimate::MachineAction};
use std::env;

#[test]
#[ignore = "Replaces the C64 session and expansion. Requires idle PAL BASIC, original.reu and MC_FROGGER_CONSENT=checkpoint-and-restore"]
fn live_frogger_checkpoint() -> Result<()> {
    round_trip(false)
}

#[test]
#[ignore = "Replaces the C64 session and expansion. Requires idle PAL BASIC, original.reu and MC_WIZBALL_CONSENT=checkpoint-and-restore"]
fn live_wizball_checkpoint() -> Result<()> {
    round_trip(true)
}

fn round_trip(wiz: bool) -> Result<()> {
    let alternate = wiz && env::var("MC_WIZBALL_MAP").as_deref() == Ok("alternate");
    let deep = wiz && env::var("MC_WIZBALL_STACK").as_deref() == Ok("deep");
    let prefix = if wiz { "MC_WIZBALL" } else { "MC_FROGGER" };
    let var = |k: &str| env::var(k).map_err(|_| format!("Missing {k}"));
    ensure(
        var(&format!("{prefix}_CONSENT"))? == "checkpoint-and-restore",
        "Consent required",
    )?;
    let ext = var(&format!("{prefix}_MODE"))?;
    let mode = match ext.as_str() {
        "georam" => reu::Mode::GeoRam,
        "reu" => reu::Mode::Reu,
        _ => return Err("Invalid mode".into()),
    };
    let geo = mode == reu::Mode::GeoRam;
    ensure(
        !alternate || (geo && !deep),
        "Use alternate mapping with GeoRAM alone",
    )?;
    let host = var("MC_REU_HOST")?;
    let id = var("MC_REU_DEVICE_ID")?;
    let root = std::path::PathBuf::from(var(&format!("{prefix}_DIR"))?);
    let read = |path: &Path| fs::read(path).map_err(|e| e.to_string());
    let original = read(&root.join("original.reu"))?;
    let file = if wiz {
        var("MC_WIZBALL_CRT")?
    } else {
        var("MC_FROGGER_PRG")?
    };
    let image = read(Path::new(&file))?;
    if !wiz {
        ensure(
            Sha256::digest(&image)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
                == "1626a95699c29db3649e4298e94c4e2e01629da9ac001f6be9690347b829c80f",
            "Expected crunched OneLoad64 v5 Frogger PRG",
        )?;
    }
    let dir = root.join(format!("{ext}-{}", chrono::Utc::now().format("%H%M%S-%f")));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    eprintln!("Evidence: {}", dir.display());
    let client = UltimateClient::new(&host, 80, "")?;
    let site = Site::parse_url(&format!("ftp://anonymous@{host}")).ok_or("Invalid host")?;
    net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
    let c = ftp::register_ultimate(&site, client).map_err(|e| e.to_string())?;
    let config = c.configuration()?.snapshot;
    let identity = || {
        ensure(
            !id.is_empty()
                && c.info()?.unique_id.as_ref() == Some(&id)
                && c.configuration()?.snapshot.settings == config.settings,
            "Device or settings changed",
        )
    };
    identity()?;
    ensure(
        mapping(&config, mode)? == 131072 && original.len() == 131072,
        "Expected 128 KiB",
    )?;
    c.require_native_basic()?;
    let monitor = Monitor {
        cancelled: Default::default(),
        report: &|event| match event {
            reu::Update::Diagnostic(s)
                if s.contains("matched all") || s.contains("GeoRAM bank") =>
            {
                eprintln!("{s}")
            }
            reu::Update::Step(step) => eprintln!("{step:?}"),
            _ => {}
        },
    };
    let export = |name: &str| -> Result<Vec<u8>> {
        let path = dir.join(format!("{name}.{ext}"));
        reu::export(&c, &site, &config, &path, false, &monitor)?;
        read(&path)
    };
    ensure(
        export("before")? == original,
        "Expansion differs from original",
    )?;
    let restore_image = |path: &Path| -> Result<()> {
        identity()?;
        let img = reu::Image::local(path, &config, &monitor)?;
        eprintln!(
            "{}",
            reu::load_verified(&c, &site, &config, &img, &dir, &monitor)?
        );
        Ok(())
    };
    let mut areas = Vec::new();
    for (a, n) in [
        (0x33c, 196),
        (0x800, 0x7800),
        (0x8000, 0x2000),
        (0xc000, 4096),
    ] {
        let bytes = c.freeze_read(a, n)?;
        fs::write(dir.join(format!("{a:04x}.bin")), &bytes).map_err(|e| e.to_string())?;
        areas.push((a, bytes));
    }
    let write = |a: u16, data: &[u8]| -> Result<()> {
        for (i, chunk) in data.chunks(4096).enumerate() {
            let addr = a + (i * 4096) as u16;
            c.freeze_write(addr, chunk)?;
            ensure(
                c.freeze_read(addr, chunk.len())? == chunk,
                "RAM readback mismatch",
            )?;
        }
        Ok(())
    };
    let reset = || {
        identity()?;
        // This PRG installs a RAM CBM80 header. Reset otherwise re-enters it.
        if !wiz && c.freeze_read(0x8000, 9)? == [9, 128, 9, 128, 0xc3, 0xc2, 0xcd, 0x38, 0x30] {
            write(0x8004, &[0])?;
        }
        c.machine(MachineAction::Reset)?;
        sleep(Duration::from_millis(3200));
        c.require_native_basic()
    };
    let run = || -> Result<()> {
        let path = dir.join(format!(
            "{}.{}",
            if wiz { "wizball" } else { "frogger" },
            if geo { "mcgeo" } else { "mcreu" }
        ));
        let tap = |input: &str| -> Result<()> {
            let body = serde_json::json!({"events":[{"kind":"joystick","port":2,"inputs":[input],"transition":"tap"}]});
            let req = c
                .headers(c.agent.post(format!("{}/machine:input", c.base)))
                .header("Content-Type", "application/json");
            crate::ultimate::read_response::<serde::de::IgnoredAny>(
                req.send(body.to_string().as_bytes()),
            )
            .map(drop)
        };
        let active = || c.check_wizball_locked(&c.freeze_read(super::super::VECTORS, 6)?);
        if wiz {
            let source = MediaSource::Local(file.clone().into());
            c.launch_wizball(&source, || Ok(image.clone()))?;
            sleep(Duration::from_secs(if deep { 12 } else { 2 }));
            tap("fire")?;
            sleep(Duration::from_secs(4));
            active()?;
        } else {
            let prg = &image;
            write(0x801, &prg[2..])?;
            c.freeze_write(
                0x2d,
                &(0x801 + (prg.len() - 2) as u16).to_le_bytes().repeat(3),
            )?;
            c.freeze_write(0x277, b"RUN\r")?;
            c.freeze_write(198, &[4])?;
            sleep(Duration::from_secs(4));
            ensure(c.looks_like_frogger()?, "Frogger did not start")?;
            eprintln!(
                "Game code found, workspace CRC {:08x}",
                crc32fast::hash(&c.freeze_read(0xc000, 768)?)
            );
            use crate::ultimate::keyboard::{self, KeyEvent};
            // Wait for the actual speed prompt after the timed intro.
            let prompt = c.freeze_read(0x5d90, 24)?;
            let mut ready = false;
            for _ in 0..100 {
                if c.freeze_read(0x5e4, 24)? == prompt {
                    ready = true;
                    break;
                }
                sleep(Duration::from_millis(250));
            }
            ensure(ready, "Frogger speed prompt not displayed")?;
            keyboard::post(&c, &[KeyEvent::Tap(vec!["f"])]).map_err(|e| e.message)?;
            sleep(Duration::from_millis(1200));
            eprintln!(
                "Speed {:?}, heartbeat {:02x?}",
                c.freeze_read(0x4400, 1)?,
                c.freeze_read(0x4005, 8)?
            );
            ensure(c.freeze_read(0x4400, 1)? == [2], "Fast speed not selected")?;
        }
        // Exercise a real gameplay IRQ below the old $78 limit. Never
        // modify the saved SP or retry a restore to manufacture a pass.
        let mut path = path;
        if alternate {
            // A normal gameplay frame may never switch mapping during a test.
            // Seed the previously observed pair in a separate, local fixture.
            // Only a subsequent live capture may enter the round trip.
            let baseline = dir.join("baseline.mcgeo");
            c.capture_expansion(&site, &baseline, &monitor, mode)?;
            let mut seed = Checkpoint::read(&baseline)?;
            ensure(
                geo && seed.profile == Profile::Wizball && seed.expansion == original,
                "Invalid GeoRAM baseline",
            )?;
            seed.machine.cpu[4..].copy_from_slice(&[0x22, 0x3d]);
            seed.machine.ram[..2].copy_from_slice(&[0x22, 0x3d]);
            let fixture = dir.join("alternate-seed.mcgeo");
            fs::write(&fixture, seed.encode()?).map_err(|e| e.to_string())?;
            reset()?;
            eprintln!(
                "Seeding alternate mapping: {}",
                c.restore_expansion(&site, &fixture, &dir, &monitor, mode)?
            );
            active()?;
        }
        let mut attempts = 0;
        let cp = loop {
            if deep {
                let mut max_split = 0;
                for _ in 0..20 {
                    max_split = max_split.max(c.freeze_read(0xb1d0, 1)?[0]);
                }
                if max_split <= 14 {
                    tap("fire")?;
                    sleep(Duration::from_secs(2));
                }
            }
            c.capture_expansion(&site, &path, &monitor, mode)?;
            let saved = Checkpoint::read(&path)?;
            eprintln!(
                "Saved IRQ SP ${:02x}, mapping {:02x?}, hidden CRC {:08x}",
                saved.machine.cpu[3],
                &saved.machine.cpu[4..],
                crc32fast::hash(&saved.machine.ram[0xd000..0xe000])
            );
            if alternate {
                ensure(
                    saved.machine.cpu[4..] == [0x22, 0x3d],
                    "Alternate mapping not captured",
                )?;
                let baseline = Checkpoint::read(&dir.join("baseline.mcgeo"))?;
                ensure(
                    saved.machine.ram[0xd000..0xe000] == baseline.machine.ram[0xd000..0xe000],
                    "Hidden RAM changed under alternate mapping",
                )?;
            }
            if !deep || saved.machine.cpu[3] < 0x78 {
                break saved;
            }
            attempts += 1;
            ensure(attempts < 8, "Requested Wizball frame not observed")?;
            path.set_file_name(format!(
                "wizball-{attempts}.{}",
                if geo { "mcgeo" } else { "mcreu" }
            ));
        };
        ensure(
            cp.profile
                == if wiz {
                    Profile::Wizball
                } else {
                    Profile::Frogger
                }
                && cp.mode == mode
                && cp.expansion == original,
            "Saved image does not match",
        )?;
        eprintln!(
            "Checkpoint reopened, expansion matched. SP {:02x}, port {:02x}, controller {:02x?}",
            cp.machine.cpu[3], cp.machine.cpu[5], cp.controller
        );
        if wiz {
            active()?;
            reset()?;
            write(0x7c78, &[0; 16])?;
        } else {
            ensure(
                c.freeze_read(0xc000, 768)? == cp.machine.ram[0xc000..0xc300],
                "Capture workspace changed",
            )?;
            sleep(Duration::from_millis(500));
            ensure(
                c.freeze_read(0x4005, 32)? != cp.machine.ram[0x4005..0x4025],
                "Game did not advance",
            )?;
            reset()?;
            write(0x5c70, &[0; 32])?;
            ensure(!c.looks_like_frogger()?, "Game code still present")?;
        }
        // A verified difference proves the restore transfers expansion bytes.
        let mut changed = original.clone();
        changed[0] ^= 0x55;
        changed[131071] ^= 0xaa;
        let challenge = dir.join(format!("challenge.{ext}"));
        fs::write(&challenge, changed).map_err(|e| e.to_string())?;
        restore_image(&challenge)?;
        eprintln!("Reset, erasure and expansion challenge verified.");
        identity()?;
        eprintln!(
            "{}",
            c.restore_expansion(&site, &path, &dir, &monitor, mode)?
        );
        if wiz {
            let mut sprites = std::collections::HashSet::new();
            for i in 0..=12 {
                if i != 0 {
                    sleep(Duration::from_secs(10));
                }
                active()?;
                sprites.insert(c.freeze_read(0xd000, 8)?);
                eprintln!(
                    "Wizball active at {}s, {} sprite samples",
                    i * 10,
                    sprites.len()
                );
                if i == 3 {
                    tap("fire")?;
                }
                if i == 7 {
                    tap("right")?;
                }
            }
            ensure(sprites.len() > 1, "No sprite movement")?;
            let again = dir.join(if geo {
                "resumed.mcgeo"
            } else {
                "resumed.mcreu"
            });
            c.capture_expansion(&site, &again, &monitor, mode)?;
            let captured = Checkpoint::read(&again)?;
            ensure(
                captured.profile == Profile::Wizball
                    && captured.expansion == original
                    && captured.controller == cp.controller,
                "Restored Wizball controller or image differs",
            )?;
            if alternate {
                ensure(
                    captured.machine.cpu[4..] == cp.machine.cpu[4..]
                        && captured.machine.ram[0xd000..0xe000] == cp.machine.ram[0xd000..0xe000],
                    "Restored mapping or hidden RAM differs",
                )?;
            }
            eprintln!(
                "Recaptured mapping {:02x?}, hidden CRC {:08x}",
                &captured.machine.cpu[4..],
                crc32fast::hash(&captured.machine.ram[0xd000..0xe000])
            );
            active()?;
            eprintln!("Wizball frame, expansion and controller verified after recapture.");
            return Ok(());
        }
        for _ in 0..3 {
            sleep(Duration::from_secs(1));
            let _guard = c.lock_mount_changes()?;
            ensure(
                c.check_frogger_locked()? == cp.machine.ram[0xc000..0xc300],
                "Restored workspace differs",
            )?;
            ensure(
                c.freeze_read(0x100, 32)? == cp.machine.ram[0x100..0x120],
                "Lower stack differs",
            )?;
        }
        ensure(export("resumed")? == original, "Resumed expansion differs")?;
        eprintln!("Frogger activity, workspace, lower stack and full expansion verified.");
        Ok(())
    };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .unwrap_or_else(|_| Err("Probe panicked".into()));
    eprintln!("Test outcome {outcome:?}");
    reset()?;
    if export("after-reset")? != original {
        restore_image(&dir.join(format!("before.{ext}")))?;
        ensure(
            export("recovered")? == original,
            "Expansion recovery failed",
        )?;
    }
    for (a, bytes) in areas {
        if c.freeze_read(a, bytes.len())? != bytes {
            write(a, &bytes)?;
        }
    }
    identity()?;
    eprintln!("Original expansion and user RAM verified. BASIC idle.");
    net::disconnect(&site);
    outcome
}
