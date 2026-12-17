//! Opt-in Phase 4C/4D probes. 4D resets to BASIC. Neither changes configuration.
//! The fixture owns $4000..$46ff and its KERNAL IRQ frame. It stops at the
//! next tick boundary on command, so no application data changes during FTP.
use super::super::{UltimateClient, reu};
use crate::{ftp, net};
use monkey_commander_domain::remote::Site;
use std::{env, fs, path::PathBuf, thread::sleep, time::Duration};

const PROGRAM: &[u8] = include_bytes!("../../../tests/support/expansion_counter.bin");
const OFFSET: usize = 0x14300;
const CMD: u16 = 0x4601;

const PAGE: u16 = 0x4400;
type Result<T> = std::result::Result<T, String>;
fn require(ok: bool, message: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(message.into()) }
}
fn tick(page: &[u8]) -> u16 {
    u16::from_le_bytes([page[0], page[1]])
}
fn validate(page: &[u8], geo: bool) -> Result<()> {
    require(
        page.len() == 256
            && page[2] == u8::from(geo)
            && (3..32).all(|i| page[i] == (i as u8 ^ page[0] ^ page[1] ^ 0xa5)),
        "Counter pattern or mode mismatch",
    )?;
    require(
        page[64..67] == [0x56, page[0], 0x12]
            && page[67] & 5 == 1
            && page[68..70] == [0x5f, 0x40]
            && (32..=249).contains(&page[70]),
        "Unexpected IRQ register frame",
    )
}
fn expected(original: &[u8], page: &[u8]) -> Vec<u8> {
    let mut image = original.to_vec();
    image[OFFSET..OFFSET + 32].copy_from_slice(&page[..32]);
    image
}
fn wait(c: &UltimateClient, command: u8, ack: u8) -> Result<()> {
    for _ in 0..35 {
        sleep(Duration::from_millis(50));
        let status = c.freeze_read(CMD, 2)?;
        require(status[1] != 255, "C64 expansion comparison failed")?;
        if status == [command, ack] {
            return Ok(());
        }
    }
    Err(format!(
        "Timeout waiting for counter command {command} / ack {ack}"
    ))
}
fn page(c: &UltimateClient, geo: bool) -> Result<Vec<u8>> {
    wait(c, 1, 1)?;
    let p = c.freeze_read(PAGE, 256)?;
    eprintln!("Tick {}, IRQ Y/X/A/P/PC/SP {:02x?}", tick(&p), &p[64..71]);
    validate(&p, geo)?;
    require(
        c.freeze_read(0x101 + u16::from(p[70]), 6)? == p[64..70],
        "IRQ stack changed",
    )?;
    Ok(p)
}

// Capture hidden pages through the parked CPU. Preserve both temporary
// buffers so the second capture can be compared byte for byte.
fn machine_image(c: &UltimateClient, geo: bool) -> Result<super::Snapshot> {
    let p = page(c, geo)?;
    let mut ram = vec![0; 65536];
    for (start, end) in [(2, 0x8000), (0x8000, 0xa000), (0xc000, 0xd000)] {
        ram[start..end].copy_from_slice(&c.freeze_read(start as u16, end - start)?);
    }
    for high in super::native::HIDDEN {
        c.freeze_write(0x4605, &[high])?;
        c.freeze_write(CMD, &[5])?;
        wait(c, 1, 1)?;
        let a = usize::from(high) << 8;
        ram[a..a + 4096].copy_from_slice(&c.freeze_read(0x8000, 4096)?);
    }
    let ports = c.freeze_read(0x4606, 2)?;
    ram[..2].copy_from_slice(&ports);
    c.freeze_write(0x8000, &ram[0x8000..0x9000])?;
    c.freeze_write(0x4605, &ram[0x4605..0x4608])?;
    let cpu = vec![p[66], p[65], p[64], p[70], ports[0], ports[1]];
    let mut s = c.read_snapshot(ram, cpu, false, 0x4602)?;
    // Standard PAL KERNAL Timer A reload, not the transient running count.
    s.cia[4..6].copy_from_slice(&0x4025u16.to_le_bytes());
    s.cia[8..12].copy_from_slice(&c.freeze_read(0xdc08, 4)?);
    eprintln!(
        "CPU: {:02x?}, CIA controls: {:02x?} {:02x?}",
        s.cpu,
        &s.cia[14..16],
        &s.cia[30..32]
    );
    Ok(s)
}

fn reset_basic(c: &UltimateClient) -> Result<()> {
    c.machine(super::super::MachineAction::Reset)?;
    sleep(Duration::from_millis(2600));
    require(
        c.freeze_read(0x400, 1000)?
            .windows(6)
            .any(|s| s == [18, 5, 1, 4, 25, 46])
            && c.freeze_read(0x314, 2)? == [0x31, 0xea],
        "BASIC reset failed",
    )
}

fn verify_machine(c: &UltimateClient, geo: bool, s: &super::Snapshot) -> Result<()> {
    wait(c, 1, 1)?;
    // The 6510 has left the handoff code. Its unused stack area is safe now.
    require(
        c.freeze_read(0x314, 2)? == [0x62, 0x40],
        "Test program no longer active",
    )?;
    c.freeze_write(0x100, &s.ram[0x100..0x120])?;
    let after = machine_image(c, geo)?;
    let diffs: Vec<_> = s
        .ram
        .iter()
        .zip(&after.ram)
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .map(|(i, _)| i)
        .collect();
    if !diffs.is_empty() {
        return Err(format!(
            "{} RAM differences, first offsets {:04x?}",
            diffs.len(),
            &diffs[..diffs.len().min(10)]
        ));
    }
    require(
        s.cpu == after.cpu
            && s.color
                .iter()
                .zip(&after.color)
                .all(|(x, y)| (x ^ y) & 15 == 0),
        "CPU or colour RAM mismatch",
    )?;
    for i in [0x11, 0x16, 0x18, 0x1a, 0x20, 0x21] {
        require(s.vic[i] == after.vic[i], "VIC-II configuration mismatch")?;
    }
    require(
        s.cia[14..16] == after.cia[14..16] && s.cia[30..32] == after.cia[30..32],
        "CIA control mismatch",
    )?;
    eprintln!(
        "Verified 65536 address bytes including CPU ports, hidden RAM, restored stack, 1024 colour nibbles, VIC and CIA controls."
    );
    Ok(())
}

#[test]
fn counter_checks_both_mappings_and_frame() {
    assert!(PROGRAM.len() < 1024);
    assert_eq!(&PROGRAM[0x5f..0x62], &[0x4c, 0x5f, 0x40]);
    for geo in [false, true] {
        let mut p = [0; 256];
        p[..3].copy_from_slice(&[250, 1, geo as u8]);
        for i in 3..32 {
            p[i] = i as u8 ^ 250 ^ 1 ^ 0xa5;
        }
        p[64..71].copy_from_slice(&[0x56, 250, 0x12, 0x21, 0x5f, 0x40, 0xec]);
        validate(&p, geo).unwrap();
        let image = expected(&vec![7; 131072], &p);
        assert_eq!(&image[5 * 16384 + 3 * 256..OFFSET + 32], &p[..32]);
        assert!(
            image[..OFFSET]
                .iter()
                .chain(&image[OFFSET + 32..])
                .all(|b| *b == 7)
        );
        p[65] ^= 1;
        assert!(validate(&p, geo).is_err());
        p[65] ^= 1;
        p[8] ^= 1;
        assert!(validate(&p, geo).is_err());
    }
}

#[test]
#[ignore = "Writes 128K expansion on idle PAL BASIC, requires MC_COUNTER_MODE, MC_REU_HOST, MC_REU_DEVICE_ID, MC_COUNTER_DIR with original.reu and MC_COUNTER_CONSENT=restore-after-test"]
fn live_expansion_counter() -> Result<()> {
    exercise(false, false)
}

#[test]
#[ignore = "Resets the C64 and replaces RAM. Same environment as live_expansion_counter, MC_COUNTER_CONSENT=reset-and-restore"]
fn live_native_restore() -> Result<()> {
    exercise(true, false)
}

#[test]
#[ignore = "Phase 4E replaces the C64 session and REU. Requires MC_COUNTER_CONSENT=checkpoint-and-restore and mode reu."]
fn live_reu_checkpoint() -> Result<()> {
    require(
        env::var("MC_COUNTER_MODE").as_deref() == Ok("reu"),
        "Expected REU mode",
    )?;
    exercise(true, true)
}

#[test]
#[ignore = "Phase 4F replaces the C64 session and GeoRAM. Requires MC_COUNTER_CONSENT=checkpoint-and-restore and mode georam."]
fn live_georam_checkpoint() -> Result<()> {
    require(
        env::var("MC_COUNTER_MODE").as_deref() == Ok("georam"),
        "Expected GeoRAM mode",
    )?;
    exercise(true, true)
}

fn exercise(native: bool, combined: bool) -> Result<()> {
    let var = |key| env::var(key).map_err(|_| format!("Missing {key}"));
    require(
        var("MC_COUNTER_CONSENT")?
            == if combined {
                "checkpoint-and-restore"
            } else if native {
                "reset-and-restore"
            } else {
                "restore-after-test"
            },
        "Explicit consent required",
    )?;
    let host = var("MC_REU_HOST")?;
    let id = var("MC_REU_DEVICE_ID")?;
    let ext = var("MC_COUNTER_MODE")?;
    let geo = match ext.as_str() {
        "georam" => true,
        "reu" => false,
        _ => return Err("Invalid mode".into()),
    };
    let root = PathBuf::from(var("MC_COUNTER_DIR")?);
    let dir = root.join(format!("{ext}-{}", chrono::Utc::now().format("%H%M%S-%f")));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    eprintln!("Evidence: {}", dir.display());
    let original = fs::read(root.join("original.reu")).map_err(|e| e.to_string())?;
    require(original.len() == 131072, "Expected original 128K backup")?;
    let client = UltimateClient::new(&host, 80, "")?;
    let site = Site::parse_url(&format!("ftp://anonymous@{host}")).ok_or("Invalid address")?;
    net::connect(&site, net::Login::default(), None).map_err(|e| e.to_string())?;
    let c = ftp::register_ultimate(&site, client).map_err(|e| e.to_string())?;
    let snapshot = c.configuration()?.snapshot;
    let identity = || {
        require(
            !id.is_empty() && c.info()?.unique_id.as_ref() == Some(&id),
            "Device changed",
        )
    };
    identity()?;
    let cat = &snapshot.settings["C64 and Cartridge Settings"];
    require(
        snapshot.product == "C64 Ultimate"
            && c.video_standard()?.current == "PAL"
            && cat["Cartridge"] == ""
            && cat["REU Preload"] == "Disabled"
            && cat["Command Interface"] == "Disabled"
            && reu::capacity(&snapshot)? == 131072
            && reu::mode(&snapshot)?
                == if geo {
                    reu::Mode::GeoRam
                } else {
                    reu::Mode::Reu
                },
        "Expected idle cartridge-free PAL expansion configuration",
    )?;
    c.check_freeze_menu()?;
    let screen = c.freeze_read(0x0400, 1000)?;
    require(
        screen.windows(6).any(|s| s == [18, 5, 1, 4, 25, 46])
            && c.freeze_read(0x314, 2)? == [0x31, 0xea]
            && c.freeze_read(198, 1)? == [0],
        "Expected fresh BASIC with default IRQ",
    )?;
    let monitor = reu::Monitor::default();
    let capture = |name: &str, bytes: &[u8]| -> Result<reu::Image> {
        let path = dir.join(format!("{name}.{ext}"));
        let msg = reu::export(&c, &site, &snapshot, &path, false, &monitor)?;
        require(!msg.contains("cleanup"), &msg)?;
        let image = reu::Image::local(&path, &snapshot, &monitor)?;
        require(
            fs::read(&path).map_err(|e| e.to_string())? == bytes,
            "Expansion image differs from expected bytes",
        )?;
        eprintln!("{name} matched all {} bytes", bytes.len());
        Ok(image)
    };
    let load = |image: &reu::Image| -> Result<()> {
        identity()?;
        let result = reu::load_verified(&c, &site, &snapshot, image, &dir, &monitor)?;
        eprintln!("{result}");
        require(!result.contains("cleanup"), &result)
    };
    let backup = capture("before", &original)?;
    let scratch = c.freeze_read(0x4000, 0x700)?;
    let stage = c.freeze_read(0x8000, 8192)?;
    let loader = c.freeze_read(0xc000, 768)?;
    fs::write(dir.join("stage.bin"), &stage).map_err(|e| e.to_string())?;
    fs::write(dir.join("loader.bin"), &loader).map_err(|e| e.to_string())?;
    let keys = c.freeze_read(0x277, 9)?;
    fs::write(dir.join("scratch.bin"), &scratch).map_err(|e| e.to_string())?;
    let run = || -> Result<()> {
        c.freeze_write(0x4000, PROGRAM)?;
        c.freeze_write(0x4600, &[geo as u8, 0, 0, 0, 0])?;
        require(
            c.freeze_read(0x4000, PROGRAM.len())? == PROGRAM,
            "Code readback mismatch",
        )?;
        c.freeze_write(0x277, b"SYS16384\r")?;
        c.freeze_write(198, &[9])?;
        sleep(Duration::from_millis(1100));
        require(
            c.freeze_read(0x314, 2)? == [0x62, 0x40],
            "Test IRQ not installed",
        )?;
        if combined {
            let path = dir.join(if geo {
                "counter.mcgeo"
            } else {
                "counter.mcreu"
            });
            let report = |event| match event {
                reu::Update::Diagnostic(msg)
                    if msg.contains("Counter") || msg.contains("matched all") =>
                {
                    eprintln!("{msg}")
                }
                reu::Update::Step(s) => eprintln!("Checkpoint restore step {s:?}"),
                _ => {}
            };
            let progress = reu::Monitor {
                cancelled: Default::default(),
                report: &report,
            };
            if geo {
                c.capture_native_georam(&site, &path, &progress)?;
            } else {
                c.capture_native_reu(&site, &path, &progress)?;
            }
            let restore = |file: &std::path::Path| {
                if geo {
                    c.restore_native_georam(&site, file, &dir, &progress)
                } else {
                    c.restore_native_reu(&site, file, &dir, &progress)
                }
            };
            let saved = super::reu_checkpoint::check_counter_file(&path, &original)?;
            sleep(Duration::from_millis(1200));
            c.freeze_write(CMD, &[1])?;
            let b = page(&c, geo)?;
            require(
                tick(&b).wrapping_sub(saved) >= 20 && tick(&b).wrapping_sub(saved) < 10000,
                "Did not resume after capture",
            )?;
            capture("advanced", &expected(&original, &b))?;
            identity()?;
            reset_basic(&c)?;
            c.freeze_write(0x4000, &[0; 0x700])?;
            require(
                c.freeze_read(0x4000, 0x700)? == vec![0; 0x700],
                "Counter not erased",
            )?;
            let mut damaged = fs::read(&path).map_err(|e| e.to_string())?;
            damaged[1024] ^= 1;
            let bad = dir.join("bad.tmp");
            fs::write(&bad, damaged).map_err(|e| e.to_string())?;
            require(
                matches!(restore(&bad),Err(e) if e.contains("SHA-256")),
                "Expected checksum rejection",
            )?;
            fs::remove_file(bad).map_err(|e| e.to_string())?;
            eprintln!("BASIC reset, program erasure and corrupted file rejection confirmed.");
            if geo {
                require(
                    matches!(c.restore_native_reu(&site,&path,&dir,&progress),Err(e) if e.contains("Wrong checkpoint")),
                    "Cross-mode checkpoint accepted",
                )?;
            }
            let note = restore(&path)?;
            eprintln!("{note}");
            sleep(Duration::from_millis(450));
            c.freeze_write(CMD, &[1])?;
            let live = page(&c, geo)?;
            require(
                (2..200).contains(&tick(&live).wrapping_sub(saved)),
                "Counter did not continue after rewind",
            )?;
            capture("resumed", &expected(&original, &live))?;
            eprintln!(
                "Saved {saved}, advanced {}, rewound, running again at {}",
                tick(&b),
                tick(&live)
            );
            return Ok(());
        }
        c.freeze_write(CMD, &[1])?;
        let a = page(&c, geo)?;
        fs::write(dir.join("checkpoint.ram"), &a).map_err(|e| e.to_string())?;
        let checkpoint = capture("checkpoint", &expected(&original, &a))?;
        require(page(&c, geo)? == a, "Checkpoint changed during export")?;
        let machine = if native {
            let s = machine_image(&c, geo)?;
            fs::write(dir.join("machine.ram"), &s.ram).map_err(|e| e.to_string())?;
            fs::write(
                dir.join("machine.io"),
                [&s.color[..], &s.cpu, &s.vic, &s.cia].concat(),
            )
            .map_err(|e| e.to_string())?;
            Some(s)
        } else {
            None
        };
        c.freeze_write(CMD, &[0])?;
        wait(&c, 0, 0)?;
        sleep(Duration::from_millis(1400));
        c.freeze_write(CMD, &[1])?;
        let b = page(&c, geo)?;
        require(
            tick(&b).wrapping_sub(tick(&a)) >= 20 && b[65] != a[65],
            "Counter failed to advance",
        )?;
        capture("advanced", &expected(&original, &b))?;
        require(page(&c, geo)? == b, "Counter moved during export")?;
        if let Some(mut s) = machine {
            identity()?;
            reset_basic(&c)?;
            c.freeze_write(0x4000, &[0; 0x700])?;
            require(
                c.freeze_read(0x4000, 0x700)? == vec![0; 0x700],
                "Counter was not erased",
            )?;
            eprintln!("Reset to BASIC and verified the old program was erased.");
            load(&checkpoint)?;
            // Require a fresh acknowledgement generated by a real IRQ after RTI.
            s.ram[0x4602] = 0;
            c.restore_native(&s)?;
            s.ram[0x4602] = 1;
            verify_machine(&c, geo, &s)?;
        } else {
            load(&checkpoint)?;
            require(
                page(&c, geo)? == b,
                "Counter moved during expansion restore",
            )?;
            c.freeze_write(PAGE, &a)?;
        }
        c.freeze_write(CMD, &[2])?;
        let restored = page(&c, geo)?;
        require(
            restored == a
                && c.freeze_read(0x4604, 1)? == [15]
                && c.freeze_read(0x4500, 32)? == a[..32]
                && c.freeze_read(0x442, 2)? == [15, 11],
            "Restored frame, display or expansion mismatch",
        )?;
        c.freeze_write(CMD, &[3])?;
        let next = page(&c, geo)?;
        require(
            tick(&next) == tick(&a).wrapping_add(1),
            "Expected exactly one tick after restore",
        )?;
        capture("next", &expected(&original, &next))?;
        eprintln!(
            "Rewind {} -> {} -> {} -> {}. C64 acknowledged OK.",
            tick(&a),
            tick(&b),
            tick(&restored),
            tick(&next)
        );
        Ok(())
    };
    let test = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .unwrap_or_else(|_| Err("Counter test panicked".into()));
    eprintln!("Test outcome {test:?}");
    identity()?;
    if native && test.is_err() {
        reset_basic(&c)?;
    }
    let vector = c.freeze_read(0x314, 2)?;
    if vector == [0x62, 0x40] {
        c.freeze_write(CMD, &[4])?;
        wait(&c, 4, 4)?;
        sleep(Duration::from_millis(350));
    }
    require(
        c.freeze_read(0x314, 2)? == [0x31, 0xea] && c.freeze_read(198, 1)? == [0],
        "Stop unconfirmed. Reset before manual recovery.",
    )?;
    load(&backup)?;
    capture("restored", &original)?;
    if native {
        for (a, bytes) in [
            (0x8000, &stage[..4096]),
            (0x9000, &stage[4096..]),
            (0xc000, &loader[..]),
        ] {
            if c.freeze_read(a, bytes.len())? != bytes {
                c.freeze_write(a, bytes)?;
            }
            require(
                c.freeze_read(a, bytes.len())? == bytes,
                "Staging workspace restore failed",
            )?;
        }
    }
    c.freeze_write(0x4000, &scratch)?;
    c.freeze_write(0x277, &keys)?;
    require(
        c.freeze_read(0x4000, 0x700)? == scratch && c.freeze_read(0x277, 9)? == keys,
        "Scratch restore failed",
    )?;
    require(
        c.configuration()?.snapshot.settings == snapshot.settings,
        "Settings changed",
    )?;
    net::disconnect(&site);
    test
}
